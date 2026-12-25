import { useEffect, useState } from 'react';

export interface GitHubStats {
  stars: number;
  downloads: number;
  releases: number;
  forks: number;
  live: boolean;
}

export const FALLBACK_GITHUB_STATS: GitHubStats = {
  stars: 16,
  downloads: 443,
  releases: 26,
  forks: 1,
  live: false,
};

const CACHE_KEY = 'chalzdock_gh_stats_v1';
const CACHE_TTL_MS = 10 * 60 * 1000; // 10 minutes
const REPO_API_URL = 'https://api.github.com/repos/chals1029/ChalzDock';
const RELEASES_API_PREFIX = 'https://api.github.com/repos/chals1029/ChalzDock/releases';
const RELEASES_API_URL = `${RELEASES_API_PREFIX}?per_page=100`;
const MAX_RELEASE_PAGES = 10;

interface CachedStatsPayload {
  fetchedAt: number;
  stats: GitHubStats;
}

interface GitHubRepoResponse {
  id?: unknown;
  stargazers_count?: unknown;
  forks_count?: unknown;
}

interface GitHubReleaseAsset {
  name?: unknown;
  download_count?: unknown;
}

interface GitHubReleaseItem {
  assets?: unknown;
}

function isNonNegativeSafeInt(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

type NextPageLink =
  | { status: 'done' }
  | { status: 'next'; url: string }
  | { status: 'invalid' };

function isPositiveSafeInt(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value > 0;
}

function parseNextReleasesUrl(linkHeader: string | null, repoId: number): NextPageLink {
  if (!linkHeader) return { status: 'done' };
  const parts = linkHeader.split(',');
  for (const part of parts) {
    const match = part.match(/<([^>]+)>([\s\S]*)/);
    if (!match) continue;
    const candidateUrl = match[1].trim();
    const params = match[2];
    if (!/;\s*rel="next"/i.test(params)) continue;
    try {
      const parsed = new URL(candidateUrl);
      const isNamedRepoPath = parsed.pathname === '/repos/chals1029/ChalzDock/releases';
      const isNumericRepoPath = parsed.pathname === `/repositories/${repoId}/releases`;
      if (parsed.origin === 'https://api.github.com' && (isNamedRepoPath || isNumericRepoPath)) {
        return { status: 'next', url: parsed.toString() };
      }
      return { status: 'invalid' };
    } catch {
      return { status: 'invalid' };
    }
  }
  return { status: 'done' };
}

function accumulateReleasePage(pageJson: unknown): { releases: number; downloads: number } | null {
  if (!Array.isArray(pageJson)) return null;

  let downloads = 0;
  for (const item of pageJson as GitHubReleaseItem[]) {
    if (!item || typeof item !== 'object') return null;
    if (!Array.isArray(item.assets)) return null;

    for (const asset of item.assets as GitHubReleaseAsset[]) {
      if (!asset || typeof asset !== 'object') return null;
      if (typeof asset.name !== 'string') return null;
      if (!asset.name.toLowerCase().endsWith('.exe')) continue;
      if (!isNonNegativeSafeInt(asset.download_count)) return null;
      downloads += asset.download_count;
      if (!isNonNegativeSafeInt(downloads)) return null;
    }
  }

  const releases = pageJson.length;
  if (!isNonNegativeSafeInt(releases)) return null;

  return { releases, downloads };
}

interface ReadCacheResult {
  stats: GitHubStats;
  fresh: boolean;
}

function readCachedStats(): ReadCacheResult | null {
  if (typeof window === 'undefined') return null;
  try {
    const raw = window.localStorage.getItem(CACHE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<CachedStatsPayload>;
    const now = Date.now();
    if (
      typeof parsed.fetchedAt !== 'number' ||
      !Number.isFinite(parsed.fetchedAt) ||
      parsed.fetchedAt > now ||
      !parsed.stats ||
      typeof parsed.stats !== 'object'
    ) {
      return null;
    }

    const { stars, downloads, releases, forks } = parsed.stats;
    if (
      isNonNegativeSafeInt(stars) &&
      isNonNegativeSafeInt(downloads) &&
      isNonNegativeSafeInt(releases) &&
      isNonNegativeSafeInt(forks)
    ) {
      const fresh = now - parsed.fetchedAt < CACHE_TTL_MS;
      return {
        fresh,
        stats: {
          stars,
          downloads,
          releases,
          forks,
          live: fresh,
        },
      };
    }
    return null;
  } catch {
    return null;
  }
}

function getInitialStats(): GitHubStats {
  const cached = readCachedStats();
  if (!cached) return FALLBACK_GITHUB_STATS;
  if (cached.fresh) return cached.stats;
  return cached.stats.downloads >= FALLBACK_GITHUB_STATS.downloads
    ? cached.stats
    : FALLBACK_GITHUB_STATS;
}

function writeCache(stats: GitHubStats): void {
  if (typeof window === 'undefined') return;
  try {
    const payload: CachedStatsPayload = {
      fetchedAt: Date.now(),
      stats,
    };
    window.localStorage.setItem(CACHE_KEY, JSON.stringify(payload));
  } catch {
    // Ignore storage quota or private-mode errors
  }
}

export function useGitHubStats(): GitHubStats {
  const [stats, setStats] = useState<GitHubStats>(getInitialStats);

  useEffect(() => {
    const cached = readCachedStats();
    if (cached?.fresh) {
      setStats(cached.stats);
      return;
    }

    const controller = new AbortController();

    async function fetchStats() {
      try {
        const headers: HeadersInit = {
          Accept: 'application/vnd.github+json',
        };

        const [repoRes, firstReleasesRes] = await Promise.all([
          fetch(REPO_API_URL, { signal: controller.signal, headers }),
          fetch(RELEASES_API_URL, { signal: controller.signal, headers }),
        ]);

        if (!repoRes.ok || !firstReleasesRes.ok) {
          return;
        }

        const [repoJson, firstReleasesJson] = (await Promise.all([
          repoRes.json(),
          firstReleasesRes.json(),
        ])) as [GitHubRepoResponse, unknown];

        if (controller.signal.aborted) return;

        if (
          !repoJson ||
          typeof repoJson !== 'object' ||
          !isPositiveSafeInt(repoJson.id) ||
          !isNonNegativeSafeInt(repoJson.stargazers_count) ||
          !isNonNegativeSafeInt(repoJson.forks_count)
        ) {
          return;
        }

        const repoId = repoJson.id;
        const firstPage = accumulateReleasePage(firstReleasesJson);
        if (!firstPage) return;

        let totalReleases = firstPage.releases;
        let totalDownloads = firstPage.downloads;
        const visitedUrls = new Set<string>([RELEASES_API_URL]);
        let nextLink = parseNextReleasesUrl(firstReleasesRes.headers.get('link'), repoId);
        let pagesFetched = 1;

        while (nextLink.status === 'next' && pagesFetched < MAX_RELEASE_PAGES) {
          if (visitedUrls.has(nextLink.url)) {
            return;
          }
          visitedUrls.add(nextLink.url);

          const pageRes = await fetch(nextLink.url, { signal: controller.signal, headers });
          if (!pageRes.ok) {
            return;
          }

          const pageJson: unknown = await pageRes.json();
          if (controller.signal.aborted) return;

          const pageTotals = accumulateReleasePage(pageJson);
          if (!pageTotals) {
            return;
          }

          totalReleases += pageTotals.releases;
          totalDownloads += pageTotals.downloads;
          if (!isNonNegativeSafeInt(totalReleases) || !isNonNegativeSafeInt(totalDownloads)) {
            return;
          }

          pagesFetched += 1;
          nextLink = parseNextReleasesUrl(pageRes.headers.get('link'), repoId);
        }

        if (nextLink.status !== 'done') {
          return;
        }

        const nextStats: GitHubStats = {
          stars: repoJson.stargazers_count,
          downloads: totalDownloads,
          releases: totalReleases,
          forks: repoJson.forks_count,
          live: true,
        };

        writeCache(nextStats);
        setStats(nextStats);
      } catch {
        // Offline, aborted, or rate-limited (403): silently retain fallback/cache without poisoning cache
      }
    }

    void fetchStats();

    return () => {
      controller.abort();
    };
  }, []);

  return stats;
}
