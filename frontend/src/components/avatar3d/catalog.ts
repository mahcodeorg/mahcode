/**
 * The 3D characters a personal bot can have, from the catalog the daemon also
 * has built in. No three.js here: the sidebar and the picker use this.
 *
 * A character is stored as the bot icon `3d:<id>`. Its small picture is a
 * 6-frame strip like the 2D avatars (`scripts/screenshot-avatar-3d.mjs`).
 */
import catalog from '../../../../assets/avatars-3d/catalog.json';

export const CHARACTER_ICON_PREFIX = '3d:';

const portraits = import.meta.glob('../../assets/avatars-3d/*.webp', {
  eager: true,
  query: '?url',
  import: 'default',
}) as Record<string, string>;

export interface Character3d {
  id: string;
  /** The bot icon that selects it. */
  icon: string;
  name: string;
  authorName: string;
  authorUrl: string;
  sourceUrl: string;
  /** Changes with the model file. */
  version: string;
  /** Strip of six moods; see `BOT_AVATAR_MOOD_FRAME`. */
  portrait: string;
}

export const CHARACTERS_3D: readonly Character3d[] = catalog.models.map((model) => ({
  id: model.id,
  icon: `${CHARACTER_ICON_PREFIX}${model.id}`,
  name: model.name,
  authorName: model.author.name,
  authorUrl: model.author.url,
  sourceUrl: model.source_url,
  version: model.sha256.slice(0, 16),
  portrait: portraits[`../../assets/avatars-3d/${model.id}.webp`] ?? '',
}));

/** The character an icon names, or null for every other icon. */
export function characterOfIcon(icon: string): Character3d | null {
  const trimmed = icon.trim();
  if (!trimmed.startsWith(CHARACTER_ICON_PREFIX)) return null;
  return CHARACTERS_3D.find((c) => c.icon === trimmed) ?? null;
}
