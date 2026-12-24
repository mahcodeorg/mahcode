import { useEffect, useRef, useState, useSyncExternalStore } from 'react';

const REDUCED_MOTION = '(prefers-reduced-motion: reduce)';

function subscribe(onChange: () => void) {
  const query = window.matchMedia(REDUCED_MOTION);
  query.addEventListener('change', onChange);
  return () => query.removeEventListener('change', onChange);
}

interface AppClipProps {
  src: string;
  poster: string;
  alt: string;
  /** Width over height, so nothing shifts while the media loads. */
  ratio: string;
}

export function AppClip({ src, poster, alt, ratio }: AppClipProps) {
  const still = useSyncExternalStore(subscribe, () => window.matchMedia(REDUCED_MOTION).matches);
  const videoRef = useRef<HTMLVideoElement>(null);
  const [inView, setInView] = useState(false);
  const [stopped, setStopped] = useState(false);
  const [playing, setPlaying] = useState(false);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    const observer = new IntersectionObserver(
      ([entry]) => {
        setInView(entry!.intersectionRatio >= 0.2);
        // Also stops a clip that was started by hand while mostly off screen.
        if (!entry!.isIntersecting) video.pause();
      },
      { threshold: [0, 0.2] },
    );
    observer.observe(video);
    return () => observer.disconnect();
  }, [still]);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    if (inView && !stopped) {
      // Autoplay can be refused; the button then offers Play.
      video.play().catch(() => undefined);
    } else {
      video.pause();
    }
  }, [inView, stopped, still]);

  const toggle = () => {
    if (playing) {
      setStopped(true);
    } else {
      setStopped(false);
      videoRef.current?.play().catch(() => undefined);
    }
  };

  return (
    <div className="media" style={{ aspectRatio: ratio }}>
      {still ? (
        <img src={poster} alt={alt} />
      ) : (
        <>
          <video
            ref={videoRef}
            src={src}
            poster={poster}
            aria-label={alt}
            muted
            loop
            playsInline
            preload="none"
            onPlay={() => setPlaying(true)}
            onPause={() => setPlaying(false)}
          />
          <button
            type="button"
            className="media__toggle"
            onClick={toggle}
            aria-label={playing ? 'Pause' : 'Play'}
          >
            <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true" fill="currentColor">
              {playing ? <path d="M3 2h3.5v12H3zM9.5 2H13v12H9.5z" /> : <path d="M4 2l10 6-10 6z" />}
            </svg>
          </button>
        </>
      )}
    </div>
  );
}
