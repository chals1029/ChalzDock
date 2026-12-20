import { useState } from 'react';
import { motion, useReducedMotion } from 'motion/react';
import { Check, Copy, Download, Github } from 'lucide-react';
import { WINDOWS_RELEASE } from '../data/dockData';
import { SPRING_MASCOT } from '../lib/motionTokens';
import { MagneticButton } from './MotionPrimitives';

async function copyTextToClipboard(text: string): Promise<boolean> {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Fall through to execCommand fallback
    }
  }

  let input: HTMLTextAreaElement | null = null;
  try {
    input = document.createElement('textarea');
    input.value = text;
    input.setAttribute('readonly', '');
    input.style.position = 'fixed';
    input.style.opacity = '0';
    input.style.pointerEvents = 'none';
    document.body.appendChild(input);
    input.focus();
    input.select();
    const ok = document.execCommand('copy');
    return ok === true;
  } catch {
    return false;
  } finally {
    if (input && input.parentNode) {
      input.parentNode.removeChild(input);
    }
  }
}

export function FooterCta() {
  const reduceMotion = useReducedMotion() ?? false;
  const [copiedSha, setCopiedSha] = useState(false);

  const handleCopySha = async () => {
    const copied = await copyTextToClipboard(WINDOWS_RELEASE.sha256);
    if (copied) {
      setCopiedSha(true);
      window.setTimeout(() => setCopiedSha(false), 1800);
    } else {
      setCopiedSha(false);
    }
  };

  return (
    <footer className="border-t border-white/[0.08] pb-12 pt-20 sm:pt-24">
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        <div className="flex flex-col items-center text-center">
          <motion.img
            src="/brand/logo.png"
            alt="ChalzDock"
            width={60}
            height={60}
            whileHover={reduceMotion ? undefined : { rotate: -4, scale: 1.04 }}
            transition={SPRING_MASCOT}
            className="mb-5 h-[60px] w-[60px] select-none rounded-[16px] shadow-[0_14px_34px_rgba(0,0,0,0.65)]"
          />

          <h2 className="text-balance text-2xl font-bold tracking-[-0.03em] text-[#F4F4F5] sm:text-4xl">
            Replace your taskbar with native Rust glass.
          </h2>
          <p className="mt-3 max-w-xl text-sm leading-relaxed text-[#9EA3B0]">
            One <code className="font-mono-tabular text-[#E4E4E7]">ChalzDock.exe</code> binary with{' '}
            <code className="font-mono-tabular text-[#E4E4E7]">--watchdog</code> crash guard,
            Direct3D 11 HLSL Liquid Glass, and 11 native Dynamic Island modules.
          </p>

          <div className="mt-8 flex flex-wrap items-center justify-center gap-2.5">
            <MagneticButton>
              <a
                href={WINDOWS_RELEASE.downloadUrl}
                download={WINDOWS_RELEASE.fileName}
                className="inline-flex items-center gap-2 rounded-full bg-[#E4E4E7] px-5 py-2.5 text-sm font-semibold text-[#08090B] shadow-[0_12px_32px_rgba(0,0,0,0.65)] transition-[background-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white motion-safe:active:scale-[0.97]"
              >
                <Download className="h-4 w-4 stroke-[2.3]" />
                <span>Download {WINDOWS_RELEASE.version}</span>
              </a>
            </MagneticButton>

            <a
              href={WINDOWS_RELEASE.releaseUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-2 rounded-full border border-white/[0.12] bg-white/[0.03] px-4 py-2.5 text-sm font-medium text-[#E4E4E7] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/25 hover:bg-white/[0.07] motion-safe:active:scale-[0.97]"
            >
              <Github className="h-4 w-4" />
              <span>Release Notes</span>
            </a>
          </div>

          <p className="font-mono-tabular mt-5 text-xs text-[#9EA3B0]">
            {WINDOWS_RELEASE.version} · {WINDOWS_RELEASE.sizeLabel} ({WINDOWS_RELEASE.sizeBytes}) ·
            GPL-3.0 Unsigned
          </p>

          <div className="mt-2.5 flex max-w-full flex-wrap items-center justify-center gap-2 rounded-full border border-white/[0.08] bg-[#0E1015] px-3.5 py-1.5">
            <code className="font-mono-tabular break-all text-[11px] text-[#C4C7D0]">
              SHA-256: {WINDOWS_RELEASE.sha256}
            </code>
            <button
              type="button"
              onClick={handleCopySha}
              aria-label={copiedSha ? 'SHA-256 copied' : 'Copy full SHA-256 checksum'}
              title="Copy SHA-256"
              className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-[#9EA3B0] transition-[background-color,color,transform] duration-150 hover:bg-white/10 hover:text-[#F4F4F5] motion-safe:active:scale-95"
            >
              {copiedSha ? <Check className="h-3.5 w-3.5 text-[#E4E4E7]" /> : <Copy className="h-3.5 w-3.5" />}
            </button>
          </div>
        </div>

        {/* Clean Editorial Footer Bar */}
        <div className="mt-16 flex flex-col items-center justify-between gap-3 border-t border-white/[0.08] pt-6 text-xs text-[#7D8494] sm:flex-row">
          <div className="flex items-center gap-2 text-[#9EA3B0]">
            <img
              src="/brand/logo.png"
              alt=""
              width={18}
              height={18}
              className="h-[18px] w-[18px] rounded-[5px]"
            />
            <span className="font-medium text-[#E4E4E7]">ChalzDock</span>
            <span>· Native Rust for Windows 10 &amp; 11</span>
          </div>

          <div className="flex flex-wrap items-center justify-center gap-3 text-[#9EA3B0]">
            <a
              href={WINDOWS_RELEASE.repoUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-[#F4F4F5]"
            >
              GitHub
            </a>
            <span aria-hidden="true" className="text-zinc-700">·</span>
            <a
              href={WINDOWS_RELEASE.releasesUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-[#F4F4F5]"
            >
              Releases
            </a>
            <span aria-hidden="true" className="text-zinc-700">·</span>
            <a
              href={WINDOWS_RELEASE.privacyUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-[#F4F4F5]"
            >
              PRIVACY.md
            </a>
            <span aria-hidden="true" className="text-zinc-700">·</span>
            <a
              href={WINDOWS_RELEASE.licenseUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-[#F4F4F5]"
            >
              LICENSE (GPL-3.0)
            </a>
          </div>
        </div>
      </div>
    </footer>
  );
}
