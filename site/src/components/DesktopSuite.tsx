import { motion, useReducedMotion } from 'motion/react';
import {
  AppWindow,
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
import { SUITE_CAPABILITIES } from '../data/dockData';
import { EASE_OUT_STRONG, REDUCED_INSTANT } from '../lib/motionTokens';
import { SpotlightCard } from './MotionPrimitives';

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

// Organic wave cadence capped so later rows arrive cleanly without waiting
function suiteItemDelay(idx: number): number {
  const col = idx % 3;
  const row = Math.floor(idx / 3);
  return Math.min(0.24, row * 0.045 + col * 0.032);
}

export function DesktopSuite() {
  const reduceMotion = useReducedMotion() ?? false;

  return (
    <section id="features" className="scroll-mt-16 border-t border-[var(--rim-hairline)] py-20 sm:py-24">
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        <div className="mb-10 flex items-start gap-4">
          <img
            src="/brand/appearance.png"
            alt="ChalzDock Desktop Suite emblem"
            width={48}
            height={48}
            className="mt-0.5 h-12 w-12 shrink-0 rounded-[13px] shadow-[var(--shadow-emblem)]"
          />
          <div>
            <p className="font-mono-tabular text-[11px] font-medium uppercase tracking-[0.14em] text-[var(--ink-muted)]">
              Desktop Suite
            </p>
            <h2 className="mt-1.5 text-2xl font-bold tracking-[-0.03em] text-[var(--ink-primary)] sm:text-4xl">
              12 built-in power tools.
            </h2>
          </div>
        </div>

        {/* Hairline-Divided Capability & Shortcut Index with SpotlightCard Sheen */}
        <div className="grid grid-cols-1 border-y border-[var(--rim-hairline)] sm:grid-cols-2 lg:grid-cols-3">
          {SUITE_CAPABILITIES.map((item, idx) => {
            const Icon = SUITE_ICONS[item.id] ?? Monitor;
            const isBottomRowLg = idx >= SUITE_CAPABILITIES.length - 3;
            const isRightColLg = idx % 3 === 2;
            const isRightColSm = idx % 2 === 1;
            const cellBorders = `${
              !isBottomRowLg
                ? 'border-b border-[var(--rim-hairline)]'
                : 'border-b border-[var(--rim-hairline)] lg:border-b-0'
            } ${!isRightColLg ? 'lg:border-r lg:border-[var(--rim-hairline)]' : ''} ${
              !isRightColSm ? 'sm:border-r sm:border-[var(--rim-hairline)] lg:border-r-0' : ''
            }`;

            return (
              <SpotlightCard key={item.id} spotSize={250} className={cellBorders}>
                <motion.div
                  initial={reduceMotion ? false : { opacity: 0, y: 10 }}
                  whileInView={{ opacity: 1, y: 0 }}
                  viewport={{ once: true, amount: 0.2 }}
                  transition={
                    reduceMotion
                      ? REDUCED_INSTANT
                      : {
                          duration: 0.38,
                          delay: suiteItemDelay(idx),
                          ease: EASE_OUT_STRONG,
                        }
                  }
                  className="p-5 sm:p-6"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="font-mono-tabular text-[10px] font-medium uppercase tracking-[0.12em] text-[var(--ink-subtle)]">
                      {item.category}
                    </span>
                    {item.shortcut && (
                      <kbd className="font-mono-tabular max-w-full break-words rounded border border-[var(--rim-control)] bg-[var(--bg-pill)] px-1.5 py-0.5 text-[10px] leading-snug text-[var(--ink-platinum)]">
                        {item.shortcut}
                      </kbd>
                    )}
                  </div>

                  <div className="mt-2.5 flex items-center gap-2.5">
                    <Icon className="h-4 w-4 shrink-0 text-[var(--ink-platinum)]" />
                    <h3 className="text-[14px] font-semibold tracking-[-0.01em] text-[var(--ink-primary)]">
                      {item.title}
                    </h3>
                  </div>

                  <p className="mt-2 text-xs leading-relaxed text-[var(--ink-muted)]">{item.summary}</p>
                </motion.div>
              </SpotlightCard>
            );
          })}
        </div>
      </div>
    </section>
  );
}
