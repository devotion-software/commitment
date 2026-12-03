/** The fonts installed on this computer (Settings › Appearance). */
import { invoke } from './invoke';

export interface FontFamily {
  name: string;
  /** Every face is fixed-width. */
  monospaced: boolean;
}

export async function listFonts(): Promise<FontFamily[]> {
  return invoke<FontFamily[]>('list_fonts');
}
