import type { ConnectionError } from '../types';

export const hasWebSerial = 'serial' in navigator;

/** Turns browser Web Serial errors into clear next steps. */
export function describeConnectionError(error: unknown): ConnectionError {
  const name = error instanceof Error ? error.name : '';
  const message = error instanceof Error ? error.message : 'Unknown error';
  if (name === 'NotFoundError')
    return {
      title: 'No remote selected',
      help: 'Click Connect and pick your remote from the browser prompt.',
    };
  if (name === 'NetworkError' || name === 'InvalidStateError')
    return {
      title: 'Could not open the USB port',
      help: 'Another app or browser tab may be using it. Close that connection, replug the remote, and try again.',
    };
  return {
    title: 'Connection failed',
    help: `${message.replace(/\.?$/, '.')} Unplug and reconnect the remote, then try again.`,
  };
}

/** How to reach a VESC board. */
export type BoardConnection = 'bluetooth' | 'usb';

/** Turns the errors of connecting to a VESC board into clear next steps. */
export function describeBoardError(error: unknown, way: BoardConnection): ConnectionError {
  if (error instanceof Error && error.name === 'NotFoundError')
    return {
      title: 'No board chosen',
      help:
        way === 'usb'
          ? 'If your board was not in the list, try another cable. Some can only charge.'
          : 'If your board was not in the list, check that it is on, that Bluetooth is on in its settings, and that VESC Tool or another app is not connected to it.',
    };
  return {
    title: 'Could not connect',
    help:
      way === 'usb'
        ? 'Another app or browser tab may use this port. Close it, plug the board in again and try again.'
        : 'Go closer to the board, close VESC Tool and other apps, and try again. If the board has a Bluetooth PIN, enter it when you are asked.',
  };
}
