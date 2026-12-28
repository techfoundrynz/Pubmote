// Prints golden vectors of the packet code. See radio_golden.py.
#include "remote/comms.h"
#include "remote/protocol.h"
#include "utilities/vesc_utils.h"
#include <stdio.h>
#include <string.h>

static uint32_t seed = 0x2545F491;
static uint32_t rnd(void) {
  seed ^= seed << 13;
  seed ^= seed >> 17;
  seed ^= seed << 5;
  return seed;
}
static uint32_t below(uint32_t n) {
  return rnd() % n;
}
static void fill(uint8_t *p, size_t n) {
  for (size_t i = 0; i < n; ++i)
    p[i] = (uint8_t)(rnd() >> 11);
}
static void hex(const uint8_t *p, size_t n) {
  if (!n)
    putchar('.');
  for (size_t i = 0; i < n; ++i)
    printf("%02x", p[i]);
}
static unsigned bits(float f) {
  unsigned u;
  memcpy(&u, &f, 4);
  return u;
}
static void line(const char *op, const uint8_t *p, size_t n) {
  printf("%s ", op);
  hex(p, n);
  printf(" =");
}
static void board(const uint8_t *p, size_t n, uint32_t secret) {
  BoardTelemetry t;
  printf("board %08x ", secret);
  hex(p, n);
  if (protocol_decode_board(p, n, secret, &t))
    printf(" = %08x %d %d %d %08x %d %08x %08x %08x %d %d\n", bits(t.speed), t.dutyCycle, t.phaseUtilization,
           t.batteryUtilization, bits(t.batteryVoltage), t.batteryPercentage, bits(t.tripDistance), bits(t.motorTemp),
           bits(t.controllerTemp), (int)t.state, (int)t.switchState);
  else
    puts(" = -");
}
static void parse(size_t capacity, const uint8_t *p, size_t n) {
  static uint8_t out[600];
  size_t length, consumed;
  int result = vesc_parse_packet(p, n, out, capacity, &length, &consumed);
  printf("parse %u ", (unsigned)capacity);
  hex(p, n);
  printf(" = %d %u ", result, (unsigned)consumed);
  hex(out, length);
  puts("");
}

int main(void) {
  uint8_t data[600], out[700];
  // Telemetry: random, and every value of the bytes with a rounding rule.
  for (int i = 0; i < 1500; ++i) {
    fill(data, 40);
    uint32_t secret = (uint32_t)data[0] << 24 | data[1] << 16 | data[2] << 8 | data[3];
    size_t length = 33;
    if (i < 256)
      data[19] = data[20] = data[26] = data[32] = (uint8_t)i;
    else if (below(10) == 0)
      length = below(41);
    else if (below(20) == 0)
      secret ^= 1u << below(32);
    board(data, length, secret);
  }
  for (int i = 0; i < 400; ++i) {
    size_t length = below(12);
    fill(data, length);
    ReceiverVersion v;
    line("rver", data, length);
    if (!protocol_decode_receiver_version(data, length, &v))
      puts(" -");
    else if (v.has_vehicle_type)
      printf(" %u %u\n", v.api_version, v.vehicle_type);
    else
      printf(" %u -\n", v.api_version);

    uint8_t sender[6], channel;
    fill(sender, 6);
    length = below(6) ? 7 : below(10);
    fill(data, 10);
    if (below(4))
      memcpy(data, sender, 6);
    if (below(2))
      data[6] = (uint8_t)below(17);
    bool ble = below(2);
    uint8_t heard = (uint8_t)(1 + below(14));
    line("pair", data, length);
    printf(" ");
    hex(sender, 6);
    printf(" %d %u ", ble, heard);
    if (protocol_decode_pair_init(data, length, sender, ble, heard, &channel))
      printf("%u\n", channel);
    else
      puts("-");

    uint32_t secret;
    length = below(3) ? 4 : below(8);
    line("secret", data, length);
    if (protocol_decode_pair_secret(data, length, &secret))
      printf(" %08x\n", secret);
    else
      puts(" -");

    bool accepted;
    length = below(3) ? 1 : below(4);
    if (below(2))
      data[0] = (uint8_t)below(3);
    line("done", data, length);
    if (protocol_decode_pair_complete(data, length, &accepted))
      printf(" %d\n", accepted);
    else
      puts(" -");

    // Floats with any bits: the stick value is copied, not rounded.
    RemoteData input;
    uint32_t y = rnd(), x = rnd();
    memcpy(&input.js_y, &y, 4);
    memcpy(&input.js_x, &x, 4);
    input.bt_c = below(2), input.bt_z = below(2), input.is_rev = below(2);
    secret = rnd();
    printf("input %08x %08x %08x %d %d %d = ", secret, y, x, input.bt_c, input.bt_z, input.is_rev);
    hex(out, protocol_encode_input(out, sizeof(out), secret, &input));
    uint8_t version[3];
    fill(version, 3);
    printf("\nver %08x %u %u %u = ", secret, version[0], version[1], version[2]);
    hex(out, protocol_encode_version(out, sizeof(out), secret, version));
    printf("\nvreq %08x = ", secret);
    hex(out, protocol_encode_version_request(out, sizeof(out), secret));
    printf("\n");

    // Transport headers.
    CommsType type = below(2) ? COMMS_TYPE_BLE : COMMS_TYPE_ESPNOW;
    length = below(20);
    size_t capacity = below(3) ? 40 : below(24);
    fill(data, length);
    printf("head %d %u ", type, (unsigned)capacity);
    hex(data, length);
    printf(" = ");
    hex(out, comms_write_headers(out, capacity, data, length, type));
    printf("\n");
    if (length > 0 && below(5))
      data[0] = below(2) ? 36 : 169;
    if (length > 1 && below(4))
      data[1] = 169;
    const uint8_t *p = data;
    int left = (int)length;
    printf("strip %d ", type);
    hex(data, length);
    if (comms_strip_headers(&p, &left, type)) {
      printf(" = ");
      hex(p, (size_t)left);
      printf("\n");
    }
    else
      puts(" = -");
  }
  printf("response = ");
  hex(out, protocol_encode_pair_response(out, sizeof(out)));
  printf("\n");

  // VESC framing. Sizes around the change to two length bytes.
  for (int i = 0; i < 700; ++i) {
    size_t length = i < 6 ? (size_t)i : i < 14 ? 250u + i - 6 : below(8) ? below(60) : below(560);
    size_t capacity = below(6) ? 700 : below((uint32_t)length + 12);
    fill(data, length);
    printf("wrap %u ", (unsigned)capacity);
    hex(data, length);
    size_t total = vesc_wrap_packet(data, length, out, capacity);
    printf(" = ");
    hex(out, total);
    printf("\n");
    if (!total)
      total = vesc_wrap_packet(data, length, out, sizeof(out));
    capacity = below(5) ? 512 : below((uint32_t)length + 2);
    switch (below(6)) {
    case 0: // damaged
      if (total)
        out[below((uint32_t)total)] ^= 1u << below(8);
      break;
    case 1: // cut off
      total = below((uint32_t)total + 1);
      break;
    case 2: // followed by more
      fill(out + total, 5);
      total += 5;
      break;
    case 3: // noise
      total = below(30);
      fill(out, total);
      if (total && below(4))
        out[0] = (uint8_t)(1 + below(5));
      if (total > 2 && below(2))
        out[1] = 0;
      break;
    default:
      break;
    }
    parse(capacity, out, total);
  }
  // The form with three length bytes, which only the parser knows.
  for (int i = 0; i < 20; ++i) {
    size_t length = below(30);
    out[0] = 4, out[1] = i == 3, out[2] = 0, out[3] = (uint8_t)length;
    fill(out + 4, length);
    uint16_t crc = vesc_crc16(out + 4, (uint32_t)length);
    out[4 + length] = crc >> 8, out[5 + length] = crc & 255, out[6 + length] = i == 4 ? 2 : 3;
    parse(512, out, length + 7 - (i == 5));
  }
  return 0;
}
