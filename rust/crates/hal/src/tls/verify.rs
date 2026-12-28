//! Server certificate checks: full chain to a public root, key usage, host name.
//!
//! The one thing not checked is the date. The remote has no wall clock, and the
//! C++ firmware is built without `MBEDTLS_HAVE_TIME_DATE`, so it does not check
//! dates either.
use alloc::vec::Vec;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, TrustAnchor, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, Error, SignatureScheme};
use webpki::{EndEntityCert, KeyUsage};

#[derive(Debug)]
pub(super) struct Verifier {
    pub algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let cert = EndEntityCert::try_from(end_entity).map_err(cert_error)?;
        // The name is the cheap check, so it goes first.
        cert.verify_is_valid_for_subject_name(server_name).map_err(cert_error)?;
        #[cfg(not(target_os = "none"))]
        let test_roots = super::fake::roots();
        #[cfg(not(target_os = "none"))]
        if verify_chain(self.algorithms.all, &cert, end_entity, intermediates, &test_roots).is_ok() {
            return Ok(ServerCertVerified::assertion());
        }
        verify_chain(self.algorithms.all, &cert, end_entity, intermediates, webpki_roots::TLS_SERVER_ROOTS)
            .map_err(cert_error)?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// Checks the chain at each date on which one of the certificates became valid.
///
/// webpki always wants a date. If all certificates of a chain were ever valid
/// together, they were so when the newest of them started. So one of these dates
/// fits, whatever today's date is.
fn verify_chain(
    algorithms: &[&dyn rustls::pki_types::SignatureVerificationAlgorithm],
    cert: &EndEntityCert<'_>,
    end_entity: &CertificateDer<'_>,
    intermediates: &[CertificateDer<'_>],
    roots: &[TrustAnchor<'_>],
) -> Result<(), webpki::Error> {
    let mut starts: Vec<u64> = core::iter::once(end_entity)
        .chain(intermediates)
        .filter_map(|cert| not_before(cert))
        .collect();
    starts.sort_unstable();
    starts.dedup();
    let mut last = webpki::Error::BadDer;
    // The newest first: with a normal chain it is the only one tried.
    for start in starts.into_iter().rev() {
        let time = UnixTime::since_unix_epoch(core::time::Duration::from_secs(start));
        match cert.verify_for_usage(algorithms, roots, intermediates, time, KeyUsage::server_auth(), None, None) {
            Ok(_) => return Ok(()),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn cert_error(error: webpki::Error) -> Error {
    use webpki::Error as E;
    Error::InvalidCertificate(match error {
        E::BadDer | E::BadDerTime | E::TrailingData(_) => CertificateError::BadEncoding,
        E::CertNotValidForName(_) => CertificateError::NotValidForName,
        E::UnknownIssuer => CertificateError::UnknownIssuer,
        E::InvalidSignatureForPublicKey => CertificateError::BadSignature,
        E::RequiredEkuNotFoundContext(_) => CertificateError::InvalidPurpose,
        E::CertExpired { time, not_after } => CertificateError::ExpiredContext { time, not_after },
        E::CertNotValidYet { time, not_before } => CertificateError::NotValidYetContext { time, not_before },
        _ => CertificateError::ApplicationVerificationFailure,
    })
}

/// Reads one DER element. Returns its tag, its content and what follows.
fn der(input: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&[tag, first], mut rest) = input.split_first_chunk::<2>()?;
    let mut len = first as usize;
    if first >= 0x80 {
        let count = (first & 0x7f) as usize;
        if !(1..=3).contains(&count) || rest.len() < count {
            return None;
        }
        let (bytes, after) = rest.split_at(count);
        len = bytes.iter().fold(0, |n, &b| n << 8 | b as usize);
        rest = after;
    }
    let (content, after) = rest.split_at_checked(len)?;
    Some((tag, content, after))
}

/// Seconds since 1970 of the certificate's `notBefore`.
fn not_before(cert: &[u8]) -> Option<u64> {
    const SEQUENCE: u8 = 0x30;
    let (SEQUENCE, cert, _) = der(cert)? else { return None };
    let (SEQUENCE, mut tbs, _) = der(cert)? else { return None };
    if tbs.first() == Some(&0xa0) {
        tbs = der(tbs)?.2; // version
    }
    for _ in 0..3 {
        tbs = der(tbs)?.2; // serial number, signature algorithm, issuer
    }
    let (SEQUENCE, validity, _) = der(tbs)? else { return None };
    let (tag, text, _) = der(validity)?;
    let digits = text.strip_suffix(b"Z")?;
    let number = |digits: &[u8]| {
        digits
            .iter()
            .try_fold(0u64, |n, c| c.is_ascii_digit().then(|| n * 10 + u64::from(c - b'0')))
    };
    let (year, rest) = match tag {
        // UTCTime: 50 to 99 means 19xx (RFC 5280, 4.1.2.5.1).
        0x17 if digits.len() == 12 => {
            let year = number(&digits[..2])?;
            (if year >= 50 { 1900 + year } else { 2000 + year }, &digits[2..])
        }
        0x18 if digits.len() == 14 => (number(&digits[..4])?, &digits[4..]),
        _ => return None,
    };
    let part = |i: usize| number(&rest[2 * i..2 * i + 2]);
    let (month, day) = (part(0)?, part(1)?);
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(days_since_1970(year, month, day) * 86400 + part(2)? * 3600 + part(3)? * 60 + part(4)?)
}

/// Gregorian calendar. The year is counted from March, so leap days come last.
fn days_since_1970(year: u64, month: u64, day: u64) -> u64 {
    let (year, month) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
    year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day - 1 - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(days_since_1970(1970, 1, 1), 0);
        assert_eq!(days_since_1970(2000, 2, 29), 11016);
        assert_eq!(days_since_1970(2026, 12, 29), 20816);
    }
}
