import { motion, useReducedMotion } from 'motion/react';
import { Download, Terminal } from 'lucide-react';
import { LINUX_RELEASE, WINDOWS_RELEASE, type PlatformId } from '../data/dockData';
import { SPRING_MASCOT } from '../lib/motionTokens';

interface FooterCtaProps {
  platform: PlatformId;
}

export function FooterCta({ platform }: FooterCtaProps) {
  const reduceMotion = useReducedMotion() ?? false;
  const isWindows = platform === 'windows';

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
          <p className="mt-2.5 max-w-lg text-sm text-zinc-400">
            Single <code className="font-mono-tabular text-zinc-200">ChalzDock.exe</code> with{' '}
            <code className="font-mono-tabular text-zinc-200">--watchdog</code> taskbar guard on
            Windows, or <code className="font-mono-tabular text-zinc-200">chalzdock</code> on
            Wayland.
          </p>

          <div className="mt-8 flex flex-col items-center">
            <div className="flex flex-wrap items-center justify-center gap-2.5">
              <a
                href={WINDOWS_RELEASE.downloadUrl}
                download={WINDOWS_RELEASE.fileName}
                className={
                  isWindows
                    ? 'inline-flex items-center gap-2 rounded-full bg-[#E4E4E7] px-5 py-2.5 text-sm font-semibold text-[#08090B] shadow-[0_12px_32px_rgba(0,0,0,0.65)] transition-[background-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white motion-safe:active:scale-[0.98]'
                    : 'inline-flex items-center gap-2 rounded-full border border-white/15 bg-white/[0.06] px-4 py-2.5 text-sm font-medium text-[#E4E4E7] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/30 hover:bg-white/[0.11] motion-safe:active:scale-[0.98]'
                }
              >
                <Download className="h-4 w-4 stroke-[2.3]" />
                <span>Download for Windows</span>
              </a>

              <a
                href={LINUX_RELEASE.downloadUrl}
                download={LINUX_RELEASE.fileName}
                className={
                  !isWindows
                    ? 'inline-flex items-center gap-2 rounded-full bg-[#E4E4E7] px-5 py-2.5 text-sm font-semibold text-[#08090B] shadow-[0_12px_32px_rgba(0,0,0,0.65)] transition-[background-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white motion-safe:active:scale-[0.98]'
                    : 'inline-flex items-center gap-2 rounded-full border border-white/15 bg-white/[0.06] px-4 py-2.5 text-sm font-medium text-[#E4E4E7] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/30 hover:bg-white/[0.11] motion-safe:active:scale-[0.98]'
                }
              >
                <Terminal className="h-3.5 w-3.5 stroke-[2.1]" />
                <span>Linux (Wayland)</span>
              </a>
            </div>

            <p className="mt-4 text-xs text-zinc-400">
              Windows {WINDOWS_RELEASE.version} ({WINDOWS_RELEASE.sizeLabel}) · Linux{' '}
              {LINUX_RELEASE.version} ({LINUX_RELEASE.sizeLabel}) · GPL-3.0
            </p>
            <p className="font-mono-tabular mt-1.5 max-w-full break-all text-[11px] text-zinc-500">
              Win SHA-256: {WINDOWS_RELEASE.sha256}
            </p>
            <p className="mt-1.5 text-xs text-zinc-500">
              Verify checksums:{' '}
              <a
                href={WINDOWS_RELEASE.releaseUrl}
                target="_blank"
                rel="noopener noreferrer"
                className="text-zinc-400 underline decoration-white/20 underline-offset-2 transition-colors hover:text-zinc-200"
              >
                Windows {WINDOWS_RELEASE.version} Releases
              </a>
              {' · '}
              <a
                href={LINUX_RELEASE.sha256Url}
                target="_blank"
                rel="noopener noreferrer"
                className="text-zinc-400 underline decoration-white/20 underline-offset-2 transition-colors hover:text-zinc-200"
              >
                Linux {LINUX_RELEASE.version} SHA256SUMS.txt
              </a>
            </p>
          </div>
        </div>

        {/* Clean 1-Line Footer */}
        <div className="mt-16 flex flex-col items-center justify-between gap-2 border-t border-white/[0.07] pt-6 text-xs text-zinc-500 sm:flex-row">
          <div className="flex items-center gap-2 text-zinc-400">
            <img
              src="/brand/logo.png"
              alt=""
              width={18}
              height={18}
              className="h-[18px] w-[18px] rounded-[5px]"
            />
            <span className="font-medium text-zinc-300">ChalzDock</span>
            <span>· Built for Windows &amp; Linux</span>
          </div>

          <div className="flex flex-wrap items-center justify-center gap-3 text-zinc-400">
            <a
              href={WINDOWS_RELEASE.repoUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-zinc-100"
            >
              Windows Repo
            </a>
            <span aria-hidden="true" className="text-zinc-600">·</span>
            <a
              href={LINUX_RELEASE.repoUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-zinc-100"
            >
              Linux Repo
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
