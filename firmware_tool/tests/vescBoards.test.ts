import { describe, expect, it } from 'vitest';
import { chipFromMarking, chipOfHardware, findBoards } from '../src/utils/vescBoards';

describe('chip without a connection', () => {
  it.each([
    ['ESP32-C3-MINI-1', 'esp32c3'],
    ['esp32c3', 'esp32c3'],
    ['XIAO ESP32S3 Sense', 'esp32s3'],
    ['ESP32-S3FH4R2', 'esp32s3'],
    ['ESP32-S3-WROOM-1 N16R8', 'esp32s3'],
    ['ESP32-S3-PICO-1', 'esp32s3'],
    ['ESP32-S31-WROOM-3', 'esp32s31'],
    ['ESP32-C6-WROOM-1', 'esp32c6'],
    ['ESP32-P4', 'esp32p4'],
    ['ESP-C3-12F', 'esp32c3'],
    ['ESP32-WROOM-32E', 'esp32'],
    ['WROOM-32', 'esp32'],
    ['ESP32-PICO-D4', 'esp32'],
    ['ESP32-MINI-1', 'esp32'],
    ['ESP-32S', 'esp32'],
    // Also the name of the whole family
    ['ESP32', 'family'],
    ['VESC Express with ESP32 chip', 'family'],
    ['ESP32 mini', 'family'],
    // Two different chips, or none
    ['ESP32-C3 or ESP32-S3', null],
    ['ESP-12F', null],
    ['Thor400', null],
    ['', null],
  ])('reads %s as %s', (text, chip) => {
    expect(chipFromMarking(text)).toBe(chip);
  });

  it('finds boards by the words of their name', () => {
    expect(findBoards('trampa')).toEqual([{ name: 'Trampa VESC Express', chip: 'esp32c3' }]);
    expect(findBoards('avaspark mini').map(({ chip }) => chip)).toEqual(['esp32c3']);
    expect(findBoards('avaspark gen3').map(({ chip }) => chip)).toEqual(['esp32s3']);
    expect(findBoards('RESCUE-s3')).toEqual([{ name: 'rESCue S3', chip: 'esp32s3' }]);
    expect(findBoards('Devkit ESP32 4MB')).toHaveLength(1);
    for (const text of [
      'ennoid mk8 lcm',
      'MK9-LCM',
      'flipsky',
      'floatwheel',
      'Makerbase',
      'Thor 400',
      'zeus',
    ])
      expect(findBoards(text).map(({ chip }) => chip)).toEqual(['esp32c3']);
    for (const text of ['', ' ', 'e', '-', 'ESP32', 'CustomWheel'])
      expect(findBoards(text)).toEqual([]);
  });

  it('knows only the exact name of the hardware', () => {
    expect(chipOfHardware('VESC Express T')).toBe('esp32c3');
    expect(chipOfHardware('Dash35S')).toBe('esp32s31');
    // Not in the firmware any more
    expect(chipOfHardware('Avaspark RGB')).toBeNull();
    expect(chipOfHardware('express')).toBeNull();
  });
});
