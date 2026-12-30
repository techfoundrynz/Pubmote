const BOARD = /^([a-z]+)_esp32s3_touch_(amoled_)?(\d)(\d\d)(?:_([a-z0-9]+))?$/;

/** `leafblaster_esp32s3_touch_amoled_143_co5300` becomes `Leafblaster, 1.43 inch AMOLED (CO5300)`. */
export function boardLabel(board: string): string {
  const match = BOARD.exec(board);
  if (!match) return board;
  const [, name, amoled, inch, hundredths, driver] = match;
  return `${name[0].toUpperCase()}${name.slice(1)}, ${inch}.${hundredths} inch${amoled ? ' AMOLED' : ''}${driver ? ` (${driver.toUpperCase()})` : ''}`;
}
