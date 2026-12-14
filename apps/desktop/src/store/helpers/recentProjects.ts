export interface RecentProjectEntry {
  id: string;
  name: string;
  type: 'pbip' | 'pbix' | 'insight';
  path?: string;
  openedAt: string;
}

const RECENT_PROJECTS_KEY = 'vetrobi_recent_projects';
const LEGACY_RECENT_PROJECTS_KEY = 'prismbi_recent_projects';

export function loadRecentProjects(): RecentProjectEntry[] {
  try {
    if (typeof localStorage === 'undefined') return [];
    const raw =
      localStorage.getItem(RECENT_PROJECTS_KEY) ??
      localStorage.getItem(LEGACY_RECENT_PROJECTS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.slice(0, 8) : [];
  } catch {
    return [];
  }
}

export function saveRecentProjects(entries: RecentProjectEntry[]): void {
  try {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(RECENT_PROJECTS_KEY, JSON.stringify(entries.slice(0, 8)));
  } catch {}
}
