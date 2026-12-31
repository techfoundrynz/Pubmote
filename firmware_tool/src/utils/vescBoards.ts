/**
 * Names of the hardware in the VESC Express firmware, by the chip that the firmware is built for.
 * Source: HW_NAME and HW_TARGET in https://github.com/vedderb/vesc_express/tree/main/main/hwconf.
 * "Avaspark RGB" and "rESCue Mini" are left out, as they are not in the firmware any more.
 */
const HARDWARE: Record<string, string[]> = {
  esp32: ['Devkit ESP32 4MB', 'Devkit ESP32 16MB'],
  esp32c3: [
    'BMS RB',
    'Dash16',
    'Devkit C3',
    'Duet Expr',
    'Lifan Reg',
    'Nanolog',
    'Rmcore',
    'STR365 IO',
    'Seeed ESP32-C3',
    'VBMS-INF-MAS',
    'VBMS-INF-SAT',
    'VBMS16',
    'VBMS32',
    'VDisp',
    'VDisp 900',
    'VDisp Dual',
    'VESC Express T',
    'VESC Stick',
    'VL Link',
    'VL Scope',
    'Wcore',
  ],
  esp32c6: ['Devkit C6 FH4', 'Devkit C6 FH8'],
  esp32p4: ['P4 NRW32N16', 'P4 NRW32N16C6'],
  esp32s3: ['Avaspark RGB V3', 'Devkit S3 FH4', 'S3 FH4R2', 'S3 N16R8', 'rESCue S3'],
  esp32s31: ['Dash35S', 'Devkit S31 N16R16V', 'S31 TwinCAN'],
};

export interface Board {
  name: string;
  chip: string;
}

/**
 * Boards by the name that they are sold under, only if their chip is known.
 * Not known: CustomWheel module.
 */
const PRODUCTS: Board[] = [
  // "equipped with an esp32 C3": https://avaspark.com/products/avaspark-rgb-mini
  { name: 'AvaSpark RGB Mini', chip: 'esp32c3' },
  // The chip of these comes from the maintainers of Pubmote.
  { name: 'AvaSpark RGB Gen 3', chip: 'esp32s3' },
  { name: 'ENNOID MK8-LCM', chip: 'esp32c3' },
  { name: 'ENNOID MK9-LCM', chip: 'esp32c3' },
  { name: 'Flipsky VESC Express', chip: 'esp32c3' },
  { name: 'Floatwheel controller', chip: 'esp32c3' },
  { name: 'Fungineers Thor300', chip: 'esp32c3' },
  { name: 'Fungineers Thor400', chip: 'esp32c3' },
  { name: 'Fungineers Zeus', chip: 'esp32c3' },
  { name: 'Makerbase VESC Express', chip: 'esp32c3' },
  // hwconf/trampa/hw_xp_t.h
  { name: 'Trampa VESC Express', chip: 'esp32c3' },
];

const BOARDS: Board[] = [
  ...PRODUCTS,
  ...Object.entries(HARDWARE).flatMap(([chip, names]) => names.map((name) => ({ name, chip }))),
];

/** The chip for the exact hardware name that a VESC Express reports. */
export function chipOfHardware(name: string): string | null {
  return Object.keys(HARDWARE).find((chip) => HARDWARE[chip].includes(name)) ?? null;
}

const plain = (text: string) => text.toLowerCase().replace(/[^a-z0-9]/g, '');

/** Boards with every word of the text in their name. ESP32 does not count, as it fits them all. */
export function findBoards(text: string): Board[] {
  const words = text
    .split(/\s+/)
    .map(plain)
    .filter((word) => word && word !== 'esp32');
  if (words.join('').length < 2) return [];
  return BOARDS.filter(({ name }) => words.every((word) => plain(name).includes(word)));
}

// The modules and chips of the first ESP32, which has no letter for its series.
// Source: https://www.espressif.com/en/products/modules/esp32
const CLASSIC =
  /ESP32[\s_-]*(?:WROOM|WROVER|PICO|SOLO|MINI[\s_-]?1|D0WD|D2WD|U4WDH)|WROOM[\s_-]*32|ESP[\s_-]*32S(?!\d)/i;

/**
 * The chip from the text on a module or chip, such as `ESP32-C3-MINI-1` or `ESP32-S3FH4R2`. `family`
 * if it only says ESP32, which is also the name of the whole family. Null if there is no single chip.
 */
export function chipFromMarking(text: string): string | null {
  const series = [...text.matchAll(/ESP[\s_-]*(?:32)?[\s_-]*([CHPS]\d{1,2})(?!\d)/gi)].map(
    ([, name]) => `esp32${name.toLowerCase()}`,
  );
  if (new Set(series).size > 1) return null;
  if (series.length > 0) return series[0];
  if (CLASSIC.test(text)) return 'esp32';
  return /ESP[\s_-]*32/i.test(text) ? 'family' : null;
}
