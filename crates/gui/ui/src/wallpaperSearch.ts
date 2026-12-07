export type SearchableWallpaper = {
  title?: string | null;
  path?: string | null;
};

export function filterWallpapers<T extends SearchableWallpaper>(wallpapers: T[], query: string): T[] {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return wallpapers.slice();
  return wallpapers.filter((wallpaper) => {
    const title = (wallpaper.title ?? "").toLocaleLowerCase();
    const path = (wallpaper.path ?? "").toLocaleLowerCase();
    return title.includes(needle) || path.includes(needle);
  });
}
