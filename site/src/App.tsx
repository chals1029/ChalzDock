import { useState } from 'react';
import { MotionConfig } from 'motion/react';
import { Navbar } from './components/Navbar';
import { HeroDesktopStage } from './components/HeroDesktopStage';
import { OptimizationCompare } from './components/OptimizationCompare';
import { ArchitectureFlow } from './components/ArchitectureFlow';
import { FeatureShowcase } from './components/FeatureShowcase';
import { FooterCta } from './components/FooterCta';
import type { PlatformId } from './data/dockData';

export function App() {
  const [platform, setPlatform] = useState<PlatformId>('windows');

  return (
    <MotionConfig reducedMotion="user">
      <div className="min-h-screen overflow-x-clip bg-[#08090B] text-[#F4F4F5]">
        <Navbar platform={platform} />
        <main>
          <HeroDesktopStage platform={platform} onPlatformChange={setPlatform} />
          <OptimizationCompare platform={platform} onPlatformChange={setPlatform} />
          <ArchitectureFlow platform={platform} onPlatformChange={setPlatform} />
          <FeatureShowcase platform={platform} />
        </main>
        <FooterCta platform={platform} />
      </div>
    </MotionConfig>
  );
}

export default App;
