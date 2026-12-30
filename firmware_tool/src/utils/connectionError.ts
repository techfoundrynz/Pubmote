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
