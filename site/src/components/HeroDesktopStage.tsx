import { useMemo, useRef, useState } from 'react';
import {
  motion,
  useReducedMotion,
  useScroll,
  useSpring,
  useTransform,
} from 'motion/react';
import {
  Activity,
  Calendar,
  Download,
  HardDrive,
  Layers,
  LayoutGrid,
  Monitor,
  Music,
  Pause,
  Play,
  RotateCcw,
  Sparkles,
  Terminal,
} from 'lucide-react';
import { LINUX_RELEASE, WINDOWS_RELEASE, type PlatformId } from '../data/dockData';
import {
  HERO_VIDEO_CHAPTERS,
  type HeroChapterIconId,
} from '../data/stageData';
import { REDUCED_INSTANT, SPRING_NODE } from '../lib/motionTokens';

const CHAPTER_ICONS: Record<HeroChapterIconId, typeof Monitor> = {
  monitor: Monitor,
  music: Music,
  sparkles: Sparkles,
  layers: Layers,
  activity: Activity,
  harddrive: HardDrive,
  layoutgrid: LayoutGrid,
  calendar: Calendar,
};

const EASE_OUT = [0.23, 1, 0.32, 1] as const;

interface HeroDesktopStageProps {
  platform: PlatformId;
  onPlatformChange: (platform: PlatformId) => void;
}

const PLATFORM_TABS: { id: PlatformId; label: string; version: string }[] = [
  { id: 'windows', label: 'Windows', version: WINDOWS_RELEASE.version },
  { id: 'linux', label: 'Linux Wayland', version: LINUX_RELEASE.version },
];

export function HeroDesktopStage({ platform, onPlatformChange }: HeroDesktopStageProps) {
  const prefersReduced = useReducedMotion() ?? false;
  const isWindows = platform === 'windows';

  const stageWrapperRef = useRef<HTMLDivElement>(null);
  const { scrollYProgress } = useScroll({
    target: stageWrapperRef,
    offset: ['start end', 'center center'],
  });

  const rawRotateX = useTransform(scrollYProgress, [0, 1], [6, 0]);
  const rawScale = useTransform(scrollYProgress, [0, 1], [0.97, 1]);
  const smoothRotateX = useSpring(rawRotateX, { stiffness: 160, damping: 24 });
  const smoothScale = useSpring(rawScale, { stiffness: 160, damping: 24 });

  const videoRef = useRef<HTMLVideoElement>(null);
  const [isPlaying, setIsPlaying] = useState(false);
  const [videoFailed, setVideoFailed] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(20.67);

  const showStaticFallback = prefersReduced || videoFailed;

  const activeChapter = useMemo(() => {
    let current = HERO_VIDEO_CHAPTERS[0];
    for (const chapter of HERO_VIDEO_CHAPTERS) {
      if (currentTime + 0.05 >= chapter.time) {
        current = chapter;
      }
    }
    return current;
  }, [currentTime]);

  const progress = duration > 0 ? Math.min(1, Math.max(0, currentTime / duration)) : 0;

  const togglePlay = () => {
    const video = videoRef.current;
    if (!video) return;
    if (video.paused) {
      video.play().catch(() => {});
    } else {
      video.pause();
    }
  };

  const handleRestart = () => {
    const video = videoRef.current;
    if (!video) return;
    video.currentTime = 0;
    setCurrentTime(0);
  };

  const handleSeekChapter = (time: number) => {
    const video = videoRef.current;
    if (!video) return;
    video.currentTime = time;
    setCurrentTime(time);
  };

  return (
    <section
      id="top"
      className="relative mx-auto max-w-6xl px-4 pb-16 pt-28 sm:px-6 sm:pt-32"
    >
      {/* Above-the-fold open canvas */}
      <div className="mx-auto max-w-3xl text-center">
        <motion.div
          initial={prefersReduced ? { opacity: 0 } : { opacity: 0, y: 10 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.42, ease: EASE_OUT }}
          className="mb-5 flex justify-center"
        >
          <motion.img
            src="/brand/logo.png"
            alt="ChalzDock emblem"
            width={64}
            height={64}
            whileHover={prefersReduced ? undefined : { rotate: -5, scale: 1.05 }}
            transition={{ type: 'spring', stiffness: 360, damping: 22 }}
            className="h-16 w-16 rounded-[18px] object-cover shadow-[0_14px_34px_rgba(0,0,0,0.65)]"
          />
        </motion.div>

        <motion.h1
          initial={prefersReduced ? { opacity: 0 } : { opacity: 0, y: 12 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.45, delay: prefersReduced ? 0 : 0.04, ease: EASE_OUT }}
          className="text-balance font-bold leading-[0.98] tracking-[-0.035em] text-[#F5F7FB]"
          style={{ fontSize: 'clamp(2.5rem, 5.8vw, 4.95rem)' }}
        >
          Native Dock and Dynamic Island for Windows &amp; Linux.
        </motion.h1>

        <motion.p
          initial={prefersReduced ? { opacity: 0 } : { opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.42, delay: prefersReduced ? 0 : 0.08, ease: EASE_OUT }}
          className="mx-auto mt-5 max-w-xl text-[15px] leading-relaxed text-[#9EA3B0] sm:text-[16px]"
        >
          {isWindows
            ? 'Pure Rust on Direct3D 11, Direct2D, and DirectComposition. Single 2.90 MiB executable with HLSL Liquid Glass and zero Chromium bloat.'
            : 'Pure Rust on GTK4 and gtk4-layer-shell for Wayland. Single 313 KB release tarball with MPRIS, PipeWire, and zero Chromium bloat.'}
        </motion.p>

        {/* Tactile Monochrome Windows v1.3.0 | Linux v0.1.0 Switcher + Direct CTAs */}
        <motion.div
          initial={prefersReduced ? { opacity: 0 } : { opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.42, delay: prefersReduced ? 0 : 0.12, ease: EASE_OUT }}
          className="mt-7 flex flex-col items-center gap-4"
        >
          <div
            role="group"
            aria-label="Target platform"
            className="inline-flex max-w-full flex-wrap items-center justify-center rounded-full border border-white/10 bg-[#101216] p-1 shadow-[inset_0_1px_0_rgba(255,255,255,0.06)]"
          >
            {PLATFORM_TABS.map((tab) => {
              const active = platform === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  aria-pressed={active}
                  onClick={() => onPlatformChange(tab.id)}
                  className={`relative inline-flex items-center gap-1.5 rounded-full px-4 py-1.5 text-xs font-medium transition-colors duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#E4E4E7] motion-safe:active:scale-[0.98] ${
                    active ? 'text-[#08090B]' : 'text-[#9EA3B0] hover:text-[#F5F7FB]'
                  }`}
                >
                  {active && (
                    <motion.span
                      layoutId="hero-platform-pill"
                      transition={prefersReduced ? REDUCED_INSTANT : SPRING_NODE}
                      aria-hidden="true"
                      className="absolute inset-0 rounded-full bg-[#E4E4E7] shadow-[0_2px_10px_rgba(228,228,231,0.2)]"
                    />
                  )}
                  <span className="relative z-10 font-semibold">{tab.label}</span>
                  <span
                    className={`font-mono-tabular relative z-10 text-[11px] ${
                      active ? 'text-[#08090B]/70' : 'text-[#7D8494]'
                    }`}
                  >
                    {tab.version}
                  </span>
                </button>
              );
            })}
          </div>

          <div className="flex flex-wrap items-center justify-center gap-2.5">
            {isWindows ? (
              <>
                <a
                  href={WINDOWS_RELEASE.downloadUrl}
                  download={WINDOWS_RELEASE.fileName}
                  className="inline-flex items-center gap-2 rounded-full bg-[#E4E4E7] px-5 py-2.5 text-sm font-semibold text-[#08090B] shadow-[0_10px_30px_rgba(228,228,231,0.14)] transition-[background-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white motion-safe:active:scale-[0.97]"
                >
                  <Download className="h-4 w-4 stroke-[2.3]" />
                  <span>Download for Windows</span>
                </a>

                <a
                  href={LINUX_RELEASE.downloadUrl}
                  download={LINUX_RELEASE.fileName}
                  className="inline-flex items-center gap-2 rounded-full border border-white/15 bg-white/[0.06] px-4 py-2.5 text-sm font-medium text-[#E4E4E7] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/30 hover:bg-white/[0.11] motion-safe:active:scale-[0.97]"
                >
                  <Terminal className="h-3.5 w-3.5 stroke-[2.1]" />
                  <span>Linux (.tar.gz)</span>
                </a>
              </>
            ) : (
              <>
                <a
                  href={LINUX_RELEASE.downloadUrl}
                  download={LINUX_RELEASE.fileName}
                  className="inline-flex items-center gap-2 rounded-full bg-[#E4E4E7] px-5 py-2.5 text-sm font-semibold text-[#08090B] shadow-[0_10px_30px_rgba(228,228,231,0.14)] transition-[background-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white motion-safe:active:scale-[0.97]"
                >
                  <Terminal className="h-4 w-4 stroke-[2.3]" />
                  <span>Download for Linux</span>
                </a>

                <a
                  href={WINDOWS_RELEASE.downloadUrl}
                  download={WINDOWS_RELEASE.fileName}
                  className="inline-flex items-center gap-2 rounded-full border border-white/15 bg-white/[0.06] px-4 py-2.5 text-sm font-medium text-[#E4E4E7] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/30 hover:bg-white/[0.11] motion-safe:active:scale-[0.97]"
                >
                  <Download className="h-3.5 w-3.5 stroke-[2.1]" />
                  <span>Windows (.exe)</span>
                </a>
              </>
            )}

            <a
              href={isWindows ? WINDOWS_RELEASE.repoUrl : LINUX_RELEASE.repoUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-2 rounded-full border border-white/12 bg-white/[0.04] px-4 py-2.5 text-sm font-medium text-[#E4E4E7] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/25 hover:bg-white/[0.08] motion-safe:active:scale-[0.97]"
            >
              <span>GitHub</span>
            </a>
          </div>

          <span className="font-mono-tabular text-[11px] text-[#7D8494]">
            Windows 10/11 · {WINDOWS_RELEASE.version} · {WINDOWS_RELEASE.sizeLabel} ({WINDOWS_RELEASE.sizeBytes}) &nbsp;·&nbsp; Linux Wayland · {LINUX_RELEASE.version} · {LINUX_RELEASE.sizeLabel} · GPL-3.0
          </span>
        </motion.div>
      </div>

      {/* Scroll-Linked 3D Real ChalzDock Desktop Video Stage */}
      <div
        id="stage"
        ref={stageWrapperRef}
        className="relative mx-auto mt-14 max-w-5xl scroll-mt-24"
        style={{ perspective: '1200px' }}
      >
        <motion.div
          style={
            prefersReduced
              ? undefined
              : {
                  rotateX: smoothRotateX,
                  scale: smoothScale,
                  transformStyle: 'preserve-3d',
                }
          }
          className="relative aspect-video w-full overflow-hidden rounded-[20px] border border-white/[0.12] bg-[#0B0D12] shadow-[0_32px_90px_rgba(0,0,0,0.75)] sm:rounded-[24px]"
        >
          {showStaticFallback ? (
            <img
              src="/screens/desktop_hero.jpg"
              alt="ChalzDock running live on Windows desktop"
              width={1366}
              height={768}
              className="block h-full w-full select-none object-cover"
            />
          ) : (
            <>
              <video
                ref={videoRef}
                src="/media/hero-demo.mp4"
                poster="/screens/desktop_hero.jpg"
                autoPlay
                muted
                loop
                playsInline
                preload="auto"
                onClick={togglePlay}
                onPlay={() => setIsPlaying(true)}
                onPlaying={() => setIsPlaying(true)}
                onPause={() => setIsPlaying(false)}
                onLoadedData={(e) => {
                  setIsPlaying(!e.currentTarget.paused);
                }}
                onError={() => {
                  setVideoFailed(true);
                  setIsPlaying(false);
                }}
                onLoadedMetadata={(e) => {
                  const vid = e.currentTarget;
                  if (Number.isFinite(vid.duration) && vid.duration > 0) {
                    setDuration(vid.duration);
                  }
                }}
                onTimeUpdate={(e) => setCurrentTime(e.currentTarget.currentTime)}
                aria-label="ChalzDock interactive Windows desktop tour"
                className="block h-full w-full cursor-pointer select-none object-cover"
              />

              {/* Subtle 2px silver progress rail at bottom inner edge of bezel */}
              <div
                aria-hidden="true"
                className="pointer-events-none absolute inset-x-0 bottom-0 h-[2px] bg-white/10"
              >
                <div
                  style={{
                    transform: `scaleX(${progress})`,
                    transformOrigin: '0% 50%',
                  }}
                  className="h-full w-full bg-[#E4E4E7]/85 transition-transform duration-150 ease-linear"
                />
              </div>
            </>
          )}
        </motion.div>

        {/* Below the stage: Icon-Only Playback & Chapter Scrubber Pill + Quiet Caption */}
        <div className="mt-5 flex flex-col items-center gap-2.5">
          {!showStaticFallback && (
            <div
              role="group"
              aria-label="Video playback and chapter scrubber"
              className="glass-smoked inline-flex max-w-full flex-wrap items-center justify-center gap-0.5 rounded-full px-2 py-1.5 sm:gap-1"
            >
              <button
                type="button"
                onClick={togglePlay}
                aria-label={isPlaying ? 'Pause video' : 'Play video'}
                title={isPlaying ? 'Pause' : 'Play'}
                className="inline-flex h-7 w-7 items-center justify-center rounded-full text-[#E4E4E7] transition-[background-color,color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white/10 hover:text-white motion-safe:active:scale-95 sm:h-8 sm:w-8"
              >
                {isPlaying ? <Pause className="h-3.5 w-3.5 sm:h-4 sm:w-4" /> : <Play className="h-3.5 w-3.5 sm:h-4 sm:w-4" />}
                <span className="sr-only">{isPlaying ? 'Pause video' : 'Play video'}</span>
              </button>

              <button
                type="button"
                onClick={handleRestart}
                aria-label="Restart video"
                title="Restart"
                className="inline-flex h-7 w-7 items-center justify-center rounded-full text-[#9EA3B0] transition-[background-color,color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white/10 hover:text-[#F5F7FB] motion-safe:active:scale-95 sm:h-8 sm:w-8"
              >
                <RotateCcw className="h-3.5 w-3.5 sm:h-4 sm:w-4" />
                <span className="sr-only">Restart video</span>
              </button>

              <span aria-hidden="true" className="mx-0.5 h-4 w-px bg-white/12 sm:mx-1" />

              {HERO_VIDEO_CHAPTERS.map((chapter) => {
                const Icon = CHAPTER_ICONS[chapter.icon];
                const active = activeChapter.id === chapter.id;
                return (
                  <button
                    key={chapter.id}
                    type="button"
                    onClick={() => handleSeekChapter(chapter.time)}
                    aria-label={chapter.label}
                    aria-current={active ? 'step' : undefined}
                    title={chapter.label}
                    className={`inline-flex h-7 w-7 items-center justify-center rounded-full transition-[background-color,color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] motion-safe:active:scale-95 sm:h-8 sm:w-8 ${
                      active
                        ? 'bg-[#E4E4E7] text-[#08090B]'
                        : 'text-[#9EA3B0] hover:bg-white/10 hover:text-[#F5F7FB]'
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5 sm:h-4 sm:w-4" />
                    <span className="sr-only">{chapter.label}</span>
                  </button>
                );
              })}
            </div>
          )}

          <span className="font-mono-tabular text-[11px] text-[#9EA3B0]">
            {showStaticFallback
              ? 'Live Windows 11 capture · Native Direct2D & DirectComposition'
              : `Live Windows 11 capture · ${activeChapter.label}`}
          </span>
        </div>
      </div>
    </section>
  );
}
