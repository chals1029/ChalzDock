import { motion, useReducedMotion } from 'motion/react';
import {
  AppWindow,
  Bell,
  ClipboardList,
  Clock,
  Columns2,
  Download,
  Monitor,
  MonitorSmartphone,
  Pipette,
  ScanText,
  Scissors,
  Search,
  type LucideIcon,
} from 'lucide-react';
import { SUITE_CAPABILITIES } from '../data/dockData';
import { EASE_OUT_STRONG, REDUCED_INSTANT } from '../lib/motionTokens';
import { SpotlightCard } from './MotionPrimitives';

const SUITE_ICONS: Record<string, LucideIcon> = {
  'displays-ddcci': Monitor,
  'follow-display': MonitorSmartphone,
  'app-badges': Bell,
  'clipboard-manager': ClipboardList,
  'window-snapping': Columns2,
  'alt-tab-3d': AppWindow,
  'spotlight-suite': Search,
  'screen-ocr': ScanText,
  'color-picker': Pipette,
  'region-snip': Scissors,
  'local-screentime': Clock,
  'self-updater': Download,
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
    <section id="features" className="scroll-mt-16 border-t border-white/[0.08] py-20 sm:py-24">
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        <div className="mb-10 flex flex-col items-start justify-between gap-4 sm:flex-row sm:items-end">
          <div className="flex items-start gap-4">
            <img
              src="/brand/appearance.png"
              alt="ChalzDock Desktop Suite emblem"
              width={48}
              height={48}
              className="mt-0.5 h-12 w-12 shrink-0 rounded-[13px] shadow-[0_12px_30px_rgba(0,0,0,0.62)]"
            />
            <div>
              <p className="font-mono-tabular text-[11px] font-medium uppercase tracking-[0.14em] text-[#9EA3B0]">
                Complete v1.7.0 Desktop Suite
              </p>
              <h2 className="mt-1.5 text-2xl font-bold tracking-[-0.03em] text-[#F4F4F5] sm:text-4xl">
                Every Windows power tool, keyboard-ready.
              </h2>
            </div>
          </div>

          <span className="font-mono-tabular text-[11px] text-[#9EA3B0]">
            12 Integrated Tools · Zero Background Electron Apps
          </span>
        </div>

        {/* Hairline-Divided Capability & Shortcut Index with SpotlightCard Sheen */}
        <div className="grid grid-cols-1 border-y border-white/[0.08] sm:grid-cols-2 lg:grid-cols-3">
          {SUITE_CAPABILITIES.map((item, idx) => {
            const Icon = SUITE_ICONS[item.id] ?? Monitor;
            const isBottomRowLg = idx >= SUITE_CAPABILITIES.length - 3;
            const isRightColLg = idx % 3 === 2;
            const isRightColSm = idx % 2 === 1;
            const cellBorders = `${
              !isBottomRowLg
                ? 'border-b border-white/[0.08]'
                : 'border-b border-white/[0.08] lg:border-b-0'
            } ${!isRightColLg ? 'lg:border-r lg:border-white/[0.08]' : ''} ${
              !isRightColSm ? 'sm:border-r sm:border-white/[0.08] lg:border-r-0' : ''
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
                    <span className="font-mono-tabular text-[10px] font-medium uppercase tracking-[0.12em] text-[#7D8494]">
                      {item.category}
                    </span>
                    {item.shortcut && (
                      <kbd className="font-mono-tabular max-w-full break-words rounded border border-white/[0.11] bg-white/[0.04] px-1.5 py-0.5 text-[10px] leading-snug text-[#E4E4E7]">
                        {item.shortcut}
                      </kbd>
                    )}
                  </div>

                  <div className="mt-2.5 flex items-center gap-2.5">
                    <Icon className="h-4 w-4 shrink-0 text-[#E4E4E7]" />
                    <h3 className="text-[14px] font-semibold tracking-[-0.01em] text-[#F4F4F5]">
                      {item.title}
                    </h3>
                  </div>

                  <p className="mt-2 text-xs leading-relaxed text-[#9EA3B0]">{item.summary}</p>
                </motion.div>
              </SpotlightCard>
            );
          })}
        </div>
      </div>
    </section>
  );
}
