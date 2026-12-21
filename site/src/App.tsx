import { MotionConfig } from 'motion/react';
import { Navbar } from './components/Navbar';
import { HeroDesktopStage } from './components/HeroDesktopStage';
import { FeatureShowcase } from './components/FeatureShowcase';
import { OptimizationCompare } from './components/OptimizationCompare';
import { ArchitectureFlow } from './components/ArchitectureFlow';
import { DesktopSuite } from './components/DesktopSuite';
import { FooterCta } from './components/FooterCta';
import { useGitHubStats } from './hooks/useGitHubStats';
import { useTheme } from './hooks/useTheme';

export function App() {
  const githubStats = useGitHubStats();
  const { theme, toggleTheme } = useTheme();

  return (
    <MotionConfig reducedMotion="user">
      <div className="min-h-screen overflow-x-clip bg-[var(--bg-canvas)] text-[var(--ink-primary)]">
        <Navbar stats={githubStats} theme={theme} onToggleTheme={toggleTheme} />
        <main>
          <HeroDesktopStage stats={githubStats} />
          <FeatureShowcase />
          <OptimizationCompare />
          <ArchitectureFlow />
          <DesktopSuite />
        </main>
        <FooterCta />
      </div>
    </MotionConfig>
  );
}

export default App;
