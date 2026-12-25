import {
  AppWindow,
  ArrowUpRight,
  Bluetooth,
  ClipboardList,
  Clock,
  Columns2,
  Monitor,
  MonitorSmartphone,
  Pipette,
  QrCode,
  ScanText,
  Scissors,
  Search,
  type LucideIcon,
} from 'lucide-react';
import { CHALZWALL, SUITE_CAPABILITIES } from '../data/dockData';
import { waveDelay } from '../lib/motionTokens';
import { Reveal, SectionHeader, SpotlightCard } from './MotionPrimitives';

const SUITE_ICONS: Record<string, LucideIcon> = {
  'qr-drop': QrCode,
  'connected-devices': Bluetooth,
  'displays-ddcci': Monitor,
  'follow-display': MonitorSmartphone,
  'clipboard-manager': ClipboardList,
  'window-snapping': Columns2,
  'alt-tab-3d': AppWindow,
  'spotlight-suite': Search,
  'screen-ocr': ScanText,
  'color-picker': Pipette,
  'region-snip': Scissors,
  'local-screentime': Clock,
};

export function DesktopSuite() {
  return (
    <section id="features" className="scroll-mt-12 border-t border-[var(--rim-hairline)] py-20 sm:py-28">
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        <SectionHeader emblem="/brand/appearance.png" title="12 built-in power tools." />

        <div className="grid grid-cols-1 gap-px overflow-hidden rounded-[22px] border border-[var(--rim-hairline)] bg-[var(--rim-hairline)] sm:grid-cols-2 lg:grid-cols-3">
          {SUITE_CAPABILITIES.map((item, idx) => {
            const Icon = SUITE_ICONS[item.id] ?? Monitor;
            return (
              <SpotlightCard key={item.id} className="tool-cell bg-[var(--bg-card-idle)]">
                <Reveal delay={waveDelay(idx % 3)} className="p-6 sm:p-7">
                  <div className="flex h-8 items-center justify-between gap-3">
                    <Icon className="h-5 w-5 shrink-0 text-[var(--ink-platinum)]" aria-hidden="true" />
                    {item.keys && (
                      <span className="flex items-center gap-1">
                        {item.keys.map((key, keyIdx) => (
                          <kbd key={key} className="keycap" style={{ transitionDelay: `${keyIdx * 45}ms` }}>
                            {key}
                          </kbd>
                        ))}
                      </span>
                    )}
                  </div>
                  <h3 className="mt-4 text-[15px] font-semibold tracking-[-0.01em] text-[var(--ink-primary)]">
                    {item.title}
                  </h3>
                  <p className="mt-1.5 text-[13px] leading-relaxed text-[var(--ink-muted)]">{item.summary}</p>
                </Reveal>
              </SpotlightCard>
            );
          })}
        </div>

        <Reveal className="mt-6">
          <a
            href={CHALZWALL.url}
            target="_blank"
            rel="noopener noreferrer"
            className="press companion group relative flex flex-col gap-5 overflow-hidden rounded-[22px] border border-[var(--rim-subtle)] p-6 hover:border-[var(--rim-hover)] sm:flex-row sm:items-center sm:justify-between sm:p-8"
          >
            <span aria-hidden="true" className="companion-aurora motion-continuous" />
            <span className="relative">
              <span className="block text-xl font-bold tracking-[-0.025em] text-[var(--ink-primary)] sm:text-2xl">
                Pair it with ChalzWall
              </span>
              <span className="mt-1.5 block max-w-xl text-[15px] leading-relaxed text-[var(--ink-secondary)]">
                Live video wallpapers from the same maker, in a separate app. Launch it from
                ChalzDock under Settings, Surface.
              </span>
            </span>
            <span className="relative flex shrink-0 items-center gap-4">
              <span className="text-[13px] tabular-nums text-[var(--ink-secondary)]">
                {CHALZWALL.version} · {CHALZWALL.sizeLabel}
              </span>
              <span className="companion-arrow inline-flex h-10 w-10 items-center justify-center rounded-full bg-[var(--cta-primary-bg)] text-[var(--cta-primary-ink)]">
                <ArrowUpRight className="h-4 w-4" aria-hidden="true" />
              </span>
            </span>
          </a>
        </Reveal>
      </div>
    </section>
  );
}
