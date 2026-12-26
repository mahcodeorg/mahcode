/**
 * The character in its box: drawing (or picture), the draggable outline and the
 * hover controls.
 */
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent, type WheelEvent } from 'react';
import './CharacterFigure.css';
import type { ApiClient } from '../../api/http';
import type { MahcodeSocket } from '../../api/ws';
import { watchReply, type ReplySource } from '../../session/watchReply';
import { BotAvatar } from '../bots/BotAvatar';
import type { BotAvatarMood } from '../bots/botAnimatedAvatars';
import type { Character3d } from './catalog';
import { CharacterControls } from './CharacterControls';
import { clampSpot, type ChatArea, type CharacterSize, type Placement, type Spot } from './placement';
import { useCharacterViewer } from './useCharacterViewer';

/** Movement before a press becomes a drag. */
const DRAG_AFTER = 4;
const LINGER_MS = 900;

export interface CharacterFigureProps {
  api: ApiClient;
  socket?: MahcodeSocket;
  serverId: string;
  botId?: string;
  character: Character3d;
  area: ChatArea;
  placement: Placement;
  size: CharacterSize;
  mood: BotAvatarMood;
  replies?: ReplySource;
  still: boolean;
  /** Null puts the character back in its place. */
  onMove: (spot: Spot | null) => void;
  onSize: (size: CharacterSize) => void;
  onHide: () => void;
  onWheel: (deltaY: number) => void;
}

export function CharacterFigure(props: CharacterFigureProps) {
  const { api, socket, serverId, botId, character, area, placement, size, mood, replies, still, onMove } = props;
  const { width, height } = placement;
  const hostRef = useRef<HTMLDivElement>(null);
  const { status, clip, viewerRef } = useCharacterViewer({
    api,
    serverId,
    character,
    hostRef,
    enabled: true,
    width,
    height,
    still,
  });

  const press = useRef<{ id: number; x: number; y: number; from: Spot; moved: boolean } | null>(null);
  const [dragged, setDragged] = useState<Spot | null>(null);
  const [hearts, setHearts] = useState(0);
  const [shown, setShown] = useState(false);
  const linger = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const spot = dragged ?? placement.spot;

  useEffect(() => {
    viewerRef.current?.setMood(mood);
  }, [mood, status, viewerRef]);
  // Straight to the viewer: a reply streams many times a second.
  useEffect(() => {
    if (!replies || status !== 'live') return;
    return watchReply(replies, (talking) => viewerRef.current?.setTalking(talking));
  }, [replies, status, viewerRef]);
  useEffect(() => {
    if (!socket || !botId || status !== 'live') return;
    return socket.onMessage((message) => {
      if (
        message.kind === 'event' &&
        message.type === 'bot_avatar_animate' &&
        message.bot_id === botId
      ) {
        void viewerRef.current?.playAnimation(message.animation, message.loop ?? false);
      }
    });
  }, [socket, botId, status, viewerRef]);
  useEffect(() => () => clearTimeout(linger.current), []);

  const reveal = () => {
    clearTimeout(linger.current);
    setShown(true);
  };
  const fade = () => {
    clearTimeout(linger.current);
    linger.current = setTimeout(() => setShown(false), LINGER_MS);
  };

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    // No text selection, focus change or native drag behind the character.
    event.preventDefault();
    event.currentTarget.setPointerCapture?.(event.pointerId);
    press.current = { id: event.pointerId, x: event.clientX, y: event.clientY, from: spot, moved: false };
  };
  const spotFor = (event: PointerEvent) => {
    const start = press.current!;
    return clampSpot(
      { right: start.from.right - (event.clientX - start.x), bottom: start.from.bottom - (event.clientY - start.y) },
      area,
      width,
      height,
    );
  };
  const onPointerMove = (event: PointerEvent) => {
    const start = press.current;
    if (!start || start.id !== event.pointerId) return;
    if (!start.moved && Math.hypot(event.clientX - start.x, event.clientY - start.y) < DRAG_AFTER) return;
    if (!start.moved) {
      start.moved = true;
      viewerRef.current?.setHeld(true);
    }
    setDragged(spotFor(event));
  };
  const onPointerUp = (event: PointerEvent) => {
    const start = press.current;
    if (!start || start.id !== event.pointerId) return;
    if (start.moved) {
      onMove(spotFor(event));
      viewerRef.current?.setHeld(false);
    } else if (event.type === 'pointerup') {
      viewerRef.current?.click();
      setHearts((n) => n + 1);
      reveal();
      // A tap has no hover to keep the controls open.
      if (event.pointerType !== 'mouse') linger.current = setTimeout(() => setShown(false), 4000);
    }
    press.current = null;
    setDragged(null);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const step = event.shiftKey ? 64 : 16;
    const moves: Record<string, [number, number]> = {
      ArrowLeft: [step, 0],
      ArrowRight: [-step, 0],
      ArrowUp: [0, step],
      ArrowDown: [0, -step],
    };
    const move = moves[event.key];
    if (move) {
      event.preventDefault();
      onMove(clampSpot({ right: spot.right + move[0], bottom: spot.bottom + move[1] }, area, width, height));
    } else if (event.key === 'Home') {
      event.preventDefault();
      onMove(null);
    }
  };

  const picture = Math.round(width * 0.62);
  const controlsInside = area.height - spot.bottom - height < 40;

  return (
    <div
      data-testid="character-3d"
      data-character-status={status}
      data-character-mood={mood}
      className="absolute select-none"
      style={{ right: spot.right, bottom: spot.bottom, width, height }}
    >
      <div ref={hostRef} aria-hidden className="pointer-events-none absolute inset-0" />
      {status !== 'live' ? (
        <div aria-hidden className="pointer-events-none absolute inset-x-0 bottom-2 flex justify-center">
          <div style={{ width: picture, height: picture }}>
            <BotAvatar icon={character.icon} mood={mood} sizeClass="h-full w-full" className="shadow-floating" />
          </div>
        </div>
      ) : null}
      <div
        role="button"
        tabIndex={0}
        aria-label={`${character.name}. Drag to move, double-click to put back.`}
        data-testid="character-3d-hit"
        className="pointer-events-auto absolute cursor-grab touch-none focus:outline-none active:cursor-grabbing"
        style={
          status === 'live'
            ? { inset: 0, clipPath: clip ?? 'inset(12% 28% 4% 28%)' }
            : { left: (width - picture) / 2, bottom: 8, width: picture, height: picture }
        }
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        onPointerEnter={reveal}
        onPointerLeave={fade}
        onFocus={reveal}
        onBlur={fade}
        onKeyDown={onKeyDown}
        onDoubleClick={() => onMove(null)}
        onDragStart={(event) => event.preventDefault()}
        onWheel={(event: WheelEvent) => props.onWheel(event.deltaY)}
      />
      {hearts > 0 ? (
        <span key={hearts} aria-hidden className="character-heart pointer-events-none absolute left-1/2 top-[12%]">
          💖
        </span>
      ) : null}
      {shown && !dragged ? (
        <div
          className="pointer-events-auto absolute left-1/2 z-10 -translate-x-1/2"
          style={controlsInside ? { top: 4 } : { bottom: '100%' }}
          onPointerEnter={reveal}
          onPointerLeave={fade}
          onFocus={reveal}
          onBlur={fade}
        >
          <CharacterControls character={character} size={size} onSize={props.onSize} onHide={props.onHide} />
        </div>
      ) : null}
    </div>
  );
}
