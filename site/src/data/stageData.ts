export type HeroChapterIconId =
  | 'monitor'
  | 'music'
  | 'sparkles'
  | 'layers'
  | 'activity'
  | 'harddrive'
  | 'layoutgrid'
  | 'calendar';

export interface HeroVideoChapter {
  id: string;
  time: number;
  label: string;
  icon: HeroChapterIconId;
}

export const HERO_VIDEO_CHAPTERS: HeroVideoChapter[] = [
  { id: 'dock', time: 1.6, label: 'Cosine Magnification Dock', icon: 'monitor' },
  { id: 'media', time: 4.3, label: 'Dynamic Island · Media', icon: 'music' },
  { id: 'ai', time: 6.4, label: 'AI Quota Monitor', icon: 'sparkles' },
  { id: 'shelf', time: 8.4, label: 'Clipboard Shelf', icon: 'layers' },
  { id: 'monitor', time: 11.4, label: 'Live System Monitor', icon: 'activity' },
  { id: 'storage', time: 13.4, label: 'Storage & Safe Caches', icon: 'harddrive' },
  { id: 'tray', time: 15.8, label: '4-Column System Tray', icon: 'layoutgrid' },
  { id: 'clock', time: 18.3, label: 'Calendar & Focus', icon: 'calendar' },
];
