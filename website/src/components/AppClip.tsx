import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { frameStyle, type Framing } from './framing';

const REDUCED_MOTION = '(prefers-reduced-motion: reduce)';
/** The same width as the narrow framing in site.css. */
const PHONE = '(max-width: 640px)';

function useMedia(media: string) {
  const subscribe = useCallback(
    (onChange: () => void) => {
      const query = window.matchMedia(media);
      query.addEventListener('change', onChange);
      return () => query.removeEventListener('change', onChange);
    },
    [media],
  );
  return useSyncExternalStore(subscribe, () => window.matchMedia(media).matches);
}

interface AppClipProps extends Framing {
  src: string;
  poster: string;
  alt: string;
  /** A take filmed for phones, used there instead of a crop of the wide one. */
  phone?: { src: string; poster: string };
}

export function AppClip({ src, poster, alt, phone, ...framing }: AppClipProps) {
  const still = useMedia(REDUCED_MOTION);
  const narrow = useMedia(PHONE);
  const clip = phone && narrow ? phone : { src, poster };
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
  }, [still, clip.src]);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    if (inView && !stopped) {
      // Autoplay can be refused; the button then offers Play.
      video.play().catch(() => undefined);
    } else {
      video.pause();
    }
  }, [inView, stopped, still, clip.src]);

  const toggle = () => {
    if (playing) {
      setStopped(true);
    } else {
      setStopped(false);
      videoRef.current?.play().catch(() => undefined);
    }
  };

  return (
    <div className="media" style={frameStyle(framing)}>
      {still ? (
        <img src={clip.poster} alt={alt} />
      ) : (
        <>
          <video
            // A new element per take, so it starts clean when the width changes.
            key={clip.src}
            ref={videoRef}
            src={clip.src}
            poster={clip.poster}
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
