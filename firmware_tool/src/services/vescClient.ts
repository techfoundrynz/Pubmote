import { encodePacket, PacketReader } from './vescProtocol';

/** A connection that carries VESC packets. */
export interface VescLink {
  /** Bytes in one Bluetooth write. Not set over USB, which has no limit. */
  chunkSize?: number;
  write(data: Uint8Array): Promise<void>;
  /** Called with everything that arrives. */
  onData?: (data: Uint8Array) => void;
  close(): Promise<void>;
}

/** Sends requests to the device on a link and waits for their answers, one after the other. */
export class VescClient {
  private reader = new PacketReader();
  private listener: ((payload: Uint8Array) => void) | null = null;

  constructor(
    readonly link: VescLink,
    private signal: AbortSignal,
  ) {
    link.onData = (data) => this.reader.push(data).forEach((payload) => this.listener?.(payload));
  }

  /** Repeats a request until an answer fits, for which `match` is not null. Null if none does. */
  async ask<T>(
    request: ArrayLike<number>,
    match: (payload: Uint8Array) => T | null,
    tries: number,
    ms: number,
  ): Promise<T | null> {
    const packet = encodePacket(Uint8Array.from(request));
    for (let i = 0; i < tries; i++) {
      this.signal.throwIfAborted();
      // Half a packet from before must not swallow the answer.
      this.reader = new PacketReader();
      let finish!: (value: T | null) => void;
      const answer = new Promise<T | null>((resolve) => (finish = resolve));
      this.listener = (payload) => {
        const value = match(payload);
        if (value !== null) finish(value);
      };
      const stop = () => finish(null);
      this.signal.addEventListener('abort', stop);
      let timeout: ReturnType<typeof setTimeout> | undefined;
      try {
        await this.link.write(packet);
        timeout = setTimeout(stop, ms);
        const value = await answer;
        if (value !== null) return value;
      } finally {
        clearTimeout(timeout);
        this.listener = null;
        this.signal.removeEventListener('abort', stop);
      }
    }
    this.signal.throwIfAborted();
    return null;
  }
}
