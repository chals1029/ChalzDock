import { motion, useReducedMotion } from 'motion/react';
import { Download, Terminal } from 'lucide-react';
import { SPRING_MASCOT } from '../lib/motionTokens';

export function FooterCta() {
  const reduceMotion = useReducedMotion();

  return (
    <footer className="border-t border-white/[0.07] pb-12 pt-20 sm:pt-24">
      <div className="mx-auto max-w-5xl px-4">
        {/* Centered Open Stage with Clean Squircle Logo Above Heading */}
        <div className="flex flex-col items-center text-center">
          <motion.img
            src="/brand/logo.png"
            alt="ChalzDock"
            width={64}
            height={64}
            whileHover={reduceMotion ? undefined : { rotate: -4, scale: 1.04 }}
            transition={SPRING_MASCOT}
            className="mb-5 h-16 w-16 select-none rounded-[18px] shadow-[0_14px_34px_rgba(0,0,0,0.65)]"
          />

          <h2 className="text-2xl font-bold tracking-[-0.03em] text-zinc-100 sm:text-4xl">
            Run ChalzDock on your desktop.
          </h2>
          <p className="mt-2.5 max-w-md text-sm text-zinc-400">
            Single <code className="font-mono-tabular text-zinc-200">ChalzDock.exe</code> with
            self-hosted <code className="font-mono-tabular text-zinc-200">--watchdog</code> taskbar
            protection.
          </p>

          <div className="mt-8 flex flex-col items-center">
            <div className="flex flex-wrap items-center justify-center gap-2.5">
              <a
                href="/ChalzDock.exe"
                download="ChalzDock.exe"
                className="inline-flex items-center gap-2 rounded-full bg-[#E4E4E7] px-5 py-2.5 text-sm font-semibold text-[#08090B] shadow-[0_12px_32px_rgba(0,0,0,0.65)] motion-safe:transition-colors motion-safe:duration-150 hover:bg-white motion-safe:active:scale-[0.98]"
              >
                <Download className="h-4 w-4 stroke-[2.3]" />
                <span>Download for Windows</span>
              </a>

              <a
                href="https://github.com/chals1029/ChalzDockLinux/releases/latest/download/chalzdock-linux-x86_64.tar.gz"
                download="chalzdock-linux-x86_64.tar.gz"
                className="inline-flex items-center gap-2 rounded-full border border-white/15 bg-white/[0.06] px-4 py-2.5 text-sm font-medium text-[#E4E4E7] transition-colors duration-150 hover:border-white/30 hover:bg-white/[0.11] motion-safe:active:scale-[0.98]"
              >
                <Terminal className="h-3.5 w-3.5 stroke-[2.1]" />
                <span>Linux (Wayland)</span>
              </a>
            </div>

            <p className="mt-3.5 text-xs text-zinc-500">
              Windows v1.3.0 (2.90 MiB) · Linux v0.1.0 (313 KB) · GPL-3.0 —{' '}
              <a
                href="https://github.com/chals1029/ChalzDock/releases"
                target="_blank"
                rel="noopener noreferrer"
                className="text-zinc-400 underline decoration-white/20 underline-offset-2 transition-colors hover:text-zinc-200"
              >
                verify SHA-256 on GitHub Releases
              </a>
              .
            </p>
          </div>
        </div>

        {/* Clean 1-Line Footer */}
        <div className="mt-16 flex flex-col items-center justify-between gap-2 border-t border-white/[0.07] pt-6 text-xs text-zinc-500 sm:flex-row">
          <div className="flex items-center gap-2 text-zinc-400">
            <img src="/brand/logo.png" alt="" width={18} height={18} className="h-[18px] w-[18px] rounded-[5px]" />
            <span className="font-medium text-zinc-300">ChalzDock</span>
            <span>· Built for Windows</span>
          </div>

          <div className="flex flex-wrap items-center justify-center gap-3 text-zinc-400">
            <a
              href="https://github.com/chals1029/ChalzDock"
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-zinc-100"
            >
              GitHub
            </a>
            <span aria-hidden="true" className="text-zinc-600">·</span>
            <a
              href="https://github.com/chals1029/ChalzDock/blob/main/PRIVACY.md"
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-zinc-100"
            >
              Privacy
            </a>
            <span aria-hidden="true" className="text-zinc-600">·</span>
            <a
              href="https://github.com/chals1029/ChalzDock/blob/main/LICENSE"
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-zinc-100"
            >
              GPL-3.0
            </a>
            <span aria-hidden="true" className="text-zinc-600">·</span>
            <span className="text-zinc-500">© 2026 ChalzDock</span>
          </div>
        </div>
      </div>
    </footer>
  );
}
