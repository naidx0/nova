import { useContext, useEffect, useRef, useState } from 'react';
import { ArrowCounterClockwise, Check, GitBranch, MonitorPlay } from '@phosphor-icons/react';
import { Motion, useVisible } from './motion';

// Same descent curve as the 8-second render. The skids stop 40 cm off the pad.
function altitude(seconds: number) {
  const wave = Math.cos(seconds * Math.PI / 4);
  return 40 + Math.round(60 * Math.pow(Math.max(0, (wave + .55) / 1.55), 1.35));
}

const activity = [
  'Atlas read Maya’s rule',
  'Atlas checked sensors via MCP',
  'Codex built simulator.ts',
  'Replayed flight 42',
  'Kite hovered at 40 cm',
  'Atlas flagged the reward',
  'Codex patched reward.ts',
  'Iris queued 100 flights',
];

export function Kite({ step, select }: { step: number; select: (step: number) => void }) {
  const video = useRef<HTMLVideoElement>(null);
  const [ref, visible] = useVisible<HTMLDivElement>(.15);
  const moving = useContext(Motion);
  const [time, seek] = useState(4);
  const height = altitude(time);
  useEffect(() => {
    const clip = video.current!;
    clip.playbackRate = 1.6;
    if (!visible) clip.pause();
    if (!moving || !visible) return;
    void clip.play().catch(() => { /* Poster stays visible when autoplay is blocked. */ });
    return () => clip.pause();
  }, [moving, visible]);

  function replay() {
    const clip = video.current!;
    if (moving) select(0);
    clip.currentTime = 0;
    void clip.play().catch(() => { /* Keep the poster if playback is unavailable. */ });
  }

  return (
    <div ref={ref} className="rig" data-step={time < 1 ? 0 : height === 40 ? 2 : 1}>
      <div className="window-bar"><MonitorPlay />Preview
        <button type="button" onClick={replay} aria-label="Replay flight 42"><ArrowCounterClockwise />Replay</button>
      </div>
      <div className="flight-stage">
        <video ref={video} muted playsInline loop={moving} preload="none" poster="/desktop/hover.jpg"
          src="/desktop/flight-42.mp4" aria-label="Kite follows the moving pad but stops above it."
          onTimeUpdate={e => seek(e.currentTarget.currentTime)} />
        <div id="threads" aria-label="Thread activity" role="group">
          <div className="stream-title"><GitBranch />Thread activity</div>
          <ol>
            {activity.slice(Math.max(0, step - 1), step + 1).map(label => {
              const live = moving && label === activity[step] && step < activity.length - 1;
              return <li key={label}>{live ? <i className="live-dot" /> : <Check />}<span className={live ? 'shimmer' : ''}>{label}</span></li>;
            })}
          </ol>
          <div className="stream-track">
            {activity.map((label, i) =>
              <button key={label} type="button" aria-label={label} title={label} aria-pressed={i === step}
                data-past={i < step} onClick={() => select(i)} />)}
          </div>
        </div>
      </div>
      <div className="telemetry">
        <code>Flight 42</code>
        <svg viewBox="0 0 240 36" aria-hidden="true">
          {Array.from({ length: 60 }, (_, i) => (
            <rect key={i} x={i * 4} y={35 - altitude(i / 7.5) / 3} width="2" height={altitude(i / 7.5) / 3}
              fill={i <= time * 7.5 ? 'var(--text)' : 'currentColor'} opacity={i <= time * 7.5 ? 1 : .28} />
          ))}
        </svg>
        <output>{height} cm</output>
      </div>
    </div>
  );
}
