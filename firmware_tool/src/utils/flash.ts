import type { FlashProgress } from '../types';

export const isFlashing = ({ status }: FlashProgress) =>
  ['connecting', 'erasing', 'flashing', 'verifying'].includes(status);
