import type { VescLink } from './vescClient';

// The Nordic UART service, which VESC Express boards and the Bluetooth modules of VESC motor
// controllers have. Source: main/comm_ble.c in https://github.com/vedderb/vesc_express
const UART_SERVICE = '6e400001-b5a3-f393-e0a9-e50e24dcca9e';
const UART_WRITE = '6e400002-b5a3-f393-e0a9-e50e24dcca9e';
const UART_NOTIFY = '6e400003-b5a3-f393-e0a9-e50e24dcca9e';

// Fits every connection. The page cannot ask for the MTU.
const BLE_CHUNK = 20;

// The parts of Web Bluetooth that are used here, as TypeScript does not have it.
interface Characteristic extends EventTarget {
  value?: DataView;
  startNotifications(): Promise<unknown>;
  writeValueWithoutResponse(data: Uint8Array): Promise<void>;
}
interface BluetoothDevice {
  gatt: {
    connect(): Promise<{
      getPrimaryService(uuid: string): Promise<{
        getCharacteristic(uuid: string): Promise<Characteristic>;
      }>;
    }>;
    disconnect(): void;
  };
}
interface Bluetooth {
  requestDevice(options: { filters: { services: string[] }[] }): Promise<BluetoothDevice>;
}

const { bluetooth } = navigator as Navigator & { bluetooth?: Bluetooth };

export const hasWebBluetooth = !!bluetooth;

/** Lets the user pick a board and connects to it. Ends early if the signal is aborted. */
export async function openBluetooth(signal: AbortSignal): Promise<VescLink> {
  const device = await bluetooth!.requestDevice({ filters: [{ services: [UART_SERVICE] }] });
  const close = () => device.gatt.disconnect();
  signal.addEventListener('abort', close);
  try {
    signal.throwIfAborted();
    const server = await device.gatt.connect();
    const service = await server.getPrimaryService(UART_SERVICE);
    const output = await service.getCharacteristic(UART_WRITE);
    const input = await service.getCharacteristic(UART_NOTIFY);
    const link: VescLink = {
      chunkSize: BLE_CHUNK,
      async write(data) {
        const size = link.chunkSize!;
        for (let at = 0; at < data.length; at += size)
          await output.writeValueWithoutResponse(data.slice(at, at + size));
      },
      async close() {
        signal.removeEventListener('abort', close);
        close();
      },
    };
    input.addEventListener('characteristicvaluechanged', () => {
      const { value } = input;
      if (value)
        link.onData?.(new Uint8Array(value.buffer, value.byteOffset, value.byteLength).slice());
    });
    // A board with a PIN asks for it here.
    await input.startNotifications();
    signal.throwIfAborted();
    return link;
  } catch (error) {
    signal.removeEventListener('abort', close);
    close();
    throw error;
  }
}

/** Lets the user pick a USB port and opens it. This does not start the boot loader of the board. */
export async function openUsb(signal: AbortSignal): Promise<VescLink> {
  const port = await navigator.serial.requestPort();
  signal.throwIfAborted();
  await port.open({ baudRate: 115200 });
  const reader = port.readable!.getReader();
  const link: VescLink = {
    async write(data) {
      const writer = port.writable!.getWriter();
      try {
        await writer.write(data);
      } finally {
        writer.releaseLock();
      }
    },
    async close() {
      await reader.cancel().catch(() => {});
      await reading;
      await port.close().catch(() => {});
    },
  };
  const reading = (async () => {
    try {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        link.onData?.(value);
      }
    } catch {
      // The board was unplugged. The next write fails, or no answer comes.
    } finally {
      reader.releaseLock();
    }
  })();
  return link;
}
