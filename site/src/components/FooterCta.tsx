import { motion, useReducedMotion } from 'motion/react';
import { Download, Github } from 'lucide-react';
import { WINDOWS_RELEASE } from '../data/dockData';
import { SPRING_MASCOT } from '../lib/motionTokens';
import { MagneticButton } from './MotionPrimitives';

export function FooterCta() {
  const reduceMotion = useReducedMotion() ?? false;

  return (
    <footer className="border-t border-[var(--rim-hairline)] pb-12 pt-20 sm:pt-24">
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        <div className="flex flex-col items-center text-center">
          <motion.img
            src="/brand/logo.png"
            alt="ChalzDock"
            width={60}
            height={60}
            whileHover={reduceMotion ? undefined : { rotate: -4, scale: 1.04 }}
            transition={SPRING_MASCOT}
            className="mb-5 h-[60px] w-[60px] select-none rounded-[16px] shadow-[var(--shadow-logo-footer)]"
          />

          <h2 className="text-balance text-2xl font-bold tracking-[-0.03em] text-[var(--ink-primary)] sm:text-4xl">
            Native Rust glass for Windows.
          </h2>
          <p className="mt-3 max-w-xl text-sm leading-relaxed text-[var(--ink-muted)]">
            Single {WINDOWS_RELEASE.sizeLabel} executable. Zero Electron or .NET.
          </p>

          <div className="mt-8 flex flex-wrap items-center justify-center gap-2.5">
            <MagneticButton>
              <a
                href={WINDOWS_RELEASE.downloadUrl}
                download={WINDOWS_RELEASE.fileName}
                className="inline-flex items-center gap-2 rounded-full bg-[var(--cta-primary-bg)] px-5 py-2.5 text-sm font-semibold text-[var(--cta-primary-ink)] shadow-[var(--cta-footer-shadow)] transition-[background-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-[var(--cta-primary-bg-hover)] motion-safe:active:scale-[0.97]"
              >
                <Download className="h-4 w-4 stroke-[2.3]" />
                <span>Download {WINDOWS_RELEASE.version}</span>
              </a>
            </MagneticButton>

            <a
              href={WINDOWS_RELEASE.releaseUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-2 rounded-full border border-[var(--rim-cta)] bg-[var(--bg-pill-subtle)] px-4 py-2.5 text-sm font-medium text-[var(--ink-platinum)] shadow-[var(--shadow-glass-btn)] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-[var(--rim-hover)] hover:bg-[var(--bg-pill-hover)] motion-safe:active:scale-[0.97]"
            >
              <Github className="h-4 w-4" />
              <span>Release Notes</span>
            </a>
          </div>
        </div>

        {/* Clean Editorial Footer Bar */}
        <div className="mt-16 flex flex-col items-center justify-between gap-3 border-t border-[var(--rim-hairline)] pt-6 text-xs text-[var(--ink-subtle)] sm:flex-row">
          <div className="flex items-center gap-2 text-[var(--ink-muted)]">
            <img
              src="/brand/logo.png"
              alt=""
              width={18}
              height={18}
              className="h-[18px] w-[18px] rounded-[5px]"
            />
            <span className="font-medium text-[var(--ink-platinum)]">ChalzDock</span>
            <span>· Native Rust for Windows 10 &amp; 11</span>
          </div>

          <div className="flex flex-wrap items-center justify-center gap-3 text-[var(--ink-muted)]">
            <a
              href={WINDOWS_RELEASE.repoUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-[var(--ink-primary)]"
            >
              GitHub
            </a>
            <span aria-hidden="true" className="text-[var(--ink-divider-dot)]">·</span>
            <a
              href={WINDOWS_RELEASE.releasesUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-[var(--ink-primary)]"
            >
              Releases
            </a>
            <span aria-hidden="true" className="text-[var(--ink-divider-dot)]">·</span>
            <a
              href={WINDOWS_RELEASE.privacyUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-[var(--ink-primary)]"
            >
              PRIVACY.md
            </a>
            <span aria-hidden="true" className="text-[var(--ink-divider-dot)]">·</span>
            <a
              href={WINDOWS_RELEASE.licenseUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-[var(--ink-primary)]"
            >
              LICENSE (GPL-3.0-only)
            </a>
          </div>
        </div>
      </div>
    </footer>
  );
}
