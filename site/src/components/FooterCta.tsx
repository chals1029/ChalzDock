import { useEffect, useRef, useState } from 'react';
import { Check, Copy, Download, Github } from 'lucide-react';
import { WINDOWS_RELEASE } from '../data/dockData';
import { MagneticButton, Reveal } from './MotionPrimitives';

const FOOTER_LINKS = [
  { label: 'GitHub', href: WINDOWS_RELEASE.repoUrl },
  { label: 'Releases', href: WINDOWS_RELEASE.releasesUrl },
  { label: 'Privacy', href: WINDOWS_RELEASE.privacyUrl },
  { label: 'GPL-3.0-only', href: WINDOWS_RELEASE.licenseUrl },
];

function CopyHashButton() {
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(WINDOWS_RELEASE.sha256);
    } catch {
      return; // Clipboard blocked: the hash is still selectable.
    }
    setCopied(true);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopied(false), 1600);
  };

  return (
    <button
      type="button"
      onClick={copy}
      aria-label="Copy SHA-256"
      title="Copy SHA-256"
      className="press relative inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-full border border-[var(--rim-control)] bg-[var(--bg-surface)] text-[var(--ink-platinum)] hover:border-[var(--rim-hover)]"
    >
      <span className="icon-swap" data-show={!copied}>
        <Copy className="h-4 w-4" aria-hidden="true" />
      </span>
      <span className="icon-swap" data-show={copied}>
        <Check className="h-4 w-4" aria-hidden="true" />
      </span>
      <span role="status" className="sr-only">
        {copied ? 'Copied' : ''}
      </span>
    </button>
  );
}

export function FooterCta() {
  return (
    <footer className="border-t border-[var(--rim-hairline)] pb-10 pt-20 sm:pt-28">
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        <Reveal className="flex flex-col items-center text-center">
          <img
            src="/brand/logo.png"
            alt=""
            width={72}
            height={72}
            className="mb-6 h-[72px] w-[72px] select-none rounded-[19px] shadow-[var(--shadow-logo-footer)]"
          />
          <h2 className="text-balance text-[2rem] font-bold leading-[1.02] tracking-[-0.04em] text-[var(--ink-primary)] sm:text-[3.4rem]">
            Native Rust glass for Windows.
          </h2>
          <p className="mt-4 max-w-xl text-[15px] leading-relaxed text-[var(--ink-muted)] sm:text-[17px]">
            One {WINDOWS_RELEASE.sizeLabel} file. No installer, no admin prompt, no Electron or .NET.
          </p>

          <div className="mt-8 flex flex-wrap items-center justify-center gap-2.5">
            <MagneticButton>
              <a
                href={WINDOWS_RELEASE.downloadUrl}
                download={WINDOWS_RELEASE.fileName}
                className="press inline-flex items-center gap-2 rounded-full bg-[var(--cta-primary-bg)] px-5 py-2.5 text-sm font-semibold text-[var(--cta-primary-ink)] shadow-[var(--cta-footer-shadow)] hover:bg-[var(--cta-primary-bg-hover)]"
              >
                <Download className="h-4 w-4 stroke-[2.3]" aria-hidden="true" />
                <span>Download {WINDOWS_RELEASE.version}</span>
              </a>
            </MagneticButton>
            <a
              href={WINDOWS_RELEASE.releaseUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="press inline-flex items-center gap-2 rounded-full border border-[var(--rim-cta)] bg-[var(--bg-pill-subtle)] px-4 py-2.5 text-sm font-medium text-[var(--ink-platinum)] shadow-[var(--shadow-glass-btn)] hover:border-[var(--rim-hover)] hover:bg-[var(--bg-pill-hover)]"
            >
              <Github className="h-4 w-4" aria-hidden="true" />
              <span>Release notes</span>
            </a>
          </div>

          <div className="mt-12 flex w-full max-w-3xl items-center gap-4 text-left">
            <div className="min-w-0 flex-1">
              <p className="text-[13px] text-[var(--ink-muted)]">
                Check your download: {WINDOWS_RELEASE.sizeBytes}, SHA-256
              </p>
              <p className="font-mono-tabular mt-1 break-all text-[13px] leading-relaxed text-[var(--ink-secondary)]">
                {WINDOWS_RELEASE.sha256}
              </p>
            </div>
            <CopyHashButton />
          </div>
        </Reveal>

        <div className="mt-20 flex flex-col items-center justify-between gap-4 border-t border-[var(--rim-hairline)] pt-6 text-[13px] text-[var(--ink-muted)] sm:flex-row">
          <p>
            <span className="font-medium text-[var(--ink-platinum)]">ChalzDock</span> for Windows 10
            and 11
          </p>
          <nav aria-label="Footer" className="flex flex-wrap items-center justify-center gap-x-5 gap-y-2">
            {FOOTER_LINKS.map((link) => (
              <a
                key={link.label}
                href={link.href}
                target="_blank"
                rel="noopener noreferrer"
                className="rounded py-1 transition-colors duration-150 hover:text-[var(--ink-primary)]"
              >
                {link.label}
              </a>
            ))}
          </nav>
        </div>
      </div>
    </footer>
  );
}
