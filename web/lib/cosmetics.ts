/** Profile cosmetics: all free. Keep the ids in step with server/src/routes/users.rs. */

export interface Cosmetic {
  id: string;
  /** Locale key under common.cosmetics. */
  label: string;
}

export const DECORATIONS: Cosmetic[] = [
  { id: "ember_ring", label: "Ember ring" },
  { id: "flame_crown", label: "Flame crown" },
  { id: "phoenix_wings", label: "Phoenix wings" },
  { id: "halo", label: "Halo" },
  { id: "starfield", label: "Starfield" },
  { id: "frost", label: "Frost" },
  { id: "leafy", label: "Leafy" },
  { id: "neon", label: "Neon" },
  { id: "rainbow", label: "Rainbow" },
  { id: "crescent", label: "Crescent" },
];

export const EFFECTS: Cosmetic[] = [
  { id: "embers", label: "Embers" },
  { id: "snowfall", label: "Snowfall" },
  { id: "sparkles", label: "Sparkles" },
  { id: "aurora", label: "Aurora" },
  { id: "hearts", label: "Hearts" },
  { id: "confetti", label: "Confetti" },
  { id: "rain", label: "Rain" },
  { id: "fireflies", label: "Fireflies" },
];

export const NAMEPLATES: Cosmetic[] = [
  { id: "sunset", label: "Sunset" },
  { id: "ocean", label: "Ocean" },
  { id: "forest", label: "Forest" },
  { id: "midnight", label: "Midnight" },
  { id: "candy", label: "Candy" },
  { id: "lava", label: "Lava" },
  { id: "aurora", label: "Aurora" },
  { id: "gold", label: "Gold" },
];

/** 0xRRGGBB to "#rrggbb". */
export const hex = (n: number | null | undefined) => (n == null ? undefined : `#${n.toString(16).padStart(6, "0")}`);
export const fromHex = (s: string) => parseInt(s.replace("#", ""), 16);
