import type { ConnectionError } from '../types';

export const hasWebSerial = 'serial' in navigator;

/** Says what to do about a failed connection. The browser's own texts do not. */
export function describeConnectionError(error: unknown): ConnectionError {
  const name = error instanceof Error ? error.name : '';
  const message = error instanceof Error ? error.message : 'Unknown error';
  if (name === 'NotFoundError')
    return { title: 'No remote was chosen', help: 'Press Connect again and pick it in the list.' };
  if (name === 'NetworkError' || name === 'InvalidStateError')
    return {
      title: 'The USB port could not be opened',
      help: 'Another program or browser tab may be using it. Close that, plug the remote in again, then press Connect.',
    };
  return {
    title: 'The connection failed',
    help: `${message.replace(/\.?$/, '.')} Plug the remote in again, then press Connect.`,
  };
}
