import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { renderAvatarSvg, type AvatarDefinition, type AvatarMotion } from 'open-bot-avatar';
import { mountAvatar, type MountedAvatar } from 'open-bot-avatar/dom';
import { eyesFor, pilot, type PilotKey } from './pilots';
import { useReducedMotion } from './motion';

/** A decorative still: the engine's own SVG, with its accessible name removed (the control around it names it). */
export function stillSvg(definition: AvatarDefinition, color: string, eyeColor: string, mood: AvatarMotion = 'idle'): string {
  return renderAvatarSvg(definition, { color, eyeColor, depth: 6, motion: mood, gaze: { x: 0, y: 0, weight: 1 }, reducedMotion: true })
    .replace(/<title>[^<]*<\/title>/, '')
    .replace(' role="img"', ' aria-hidden="true"')
    .replace(/ aria-label="[^"]*"/, '');
}

interface PilotProps {
  who?: PilotKey;
  /** Any other open-bot-avatar definition (the next hire can be anything). */
  definition?: AvatarDefinition;
  /** Edge in px. Leave out to fill the box the stylesheet gives it. */
  size?: number;
  color?: string;
  eyeColor?: string;
  mood?: AvatarMotion;
  /** Blink, look around and follow the pointer while on screen. Stills are for lists. */
  live?: boolean;
  className?: string;
  style?: CSSProperties;
}

/**
 * A Pilot, drawn by the engine. A live one mounts only while it is on screen and the system allows
 * motion; otherwise it is the engine's still drawing of the same Pilot.
 */
export function Pilot({ who, definition, size, color, eyeColor, mood = 'idle', live = false, className = '', style }: PilotProps) {
  const spec = who ? pilot(who) : null;
  const def = definition ?? spec!.definition;
  const body = color ?? spec?.hex ?? '#6e6e6e';
  const eyes = eyeColor ?? eyesFor(body);
  const host = useRef<HTMLSpanElement>(null);
  const mounted = useRef<MountedAvatar | null>(null);
  const reduced = useReducedMotion();
  const [seen, setSeen] = useState(false);
  const on = live && seen && !reduced;

  useEffect(() => {
    if (!live || !host.current || typeof IntersectionObserver === 'undefined') return;
    const io = new IntersectionObserver(([e]) => setSeen(e.isIntersecting), { rootMargin: '120px' });
    io.observe(host.current);
    return () => io.disconnect();
  }, [live]);

  useLayoutEffect(() => {
    const el = host.current;
    if (!el) return;
    if (!on) {
      el.innerHTML = stillSvg(def, body, eyes, mood);
      return;
    }
    el.innerHTML = '';
    mounted.current = mountAvatar(el, { definition: def, color: body, eyeColor: eyes, mood, followPointer: true, label: '', reducedMotion: 'system' });
    return () => {
      mounted.current?.destroy();
      mounted.current = null;
    };
    // Mood and colour changes go through update() below; remounting would restart the blink.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [on, def]);

  useLayoutEffect(() => {
    if (mounted.current) mounted.current.update({ color: body, eyeColor: eyes, mood });
    else if (host.current && !on) host.current.innerHTML = stillSvg(def, body, eyes, mood);
  }, [body, eyes, mood, def, on]);

  return <span ref={host} className={`pilot ${className}`} aria-hidden="true" style={size ? { width: size, height: size, ...style } : style} />;
}
