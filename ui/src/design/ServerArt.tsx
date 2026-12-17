import { memo, useId, useMemo, useState } from "react";
import { seededRandom, withAlpha } from "@/lib/format";
import { cn } from "./cn";

interface ServerArtProps {
  /** Seed for the skyline (server key). */
  seed: string;
  /** Dominant server colour. */
  color: string;
  bannerUrl?: string | null;
  className?: string;
  /** Slow Ken Burns zoom (hero only). */
  kenBurns?: boolean;
  /** Lower detail for small cards. */
  compact?: boolean;
}

/** Tiled fractal noise as a data URI — cheap to composite at any size. */
const NOISE = `url("data:image/svg+xml;utf8,${encodeURIComponent(
  `<svg xmlns='http://www.w3.org/2000/svg' width='180' height='180'><filter id='n'><feTurbulence type='fractalNoise' baseFrequency='0.85' numOctaves='3' stitchTiles='stitch'/><feColorMatrix values='0 0 0 0 0.93  0 0 0 0 0.94  0 0 0 0 0.96  0 0 0 0.55 0'/></filter><rect width='100%' height='100%' filter='url(#n)'/></svg>`,
)}")`;

interface Building {
  x: number;
  w: number;
  h: number;
  windows: Array<[number, number]>;
  antenna: boolean;
}

function skyline(seed: string, layer: number, width: number, minH: number, maxH: number, windows: boolean): Building[] {
  const rnd = seededRandom(`${seed}:${layer}`);
  const out: Building[] = [];
  let x = -20;
  while (x < width + 20) {
    const w = 26 + Math.floor(rnd() * 70);
    const tall = rnd() > 0.86;
    const h = minH + rnd() * (maxH - minH) * (tall ? 1.45 : 1);
    const wins: Array<[number, number]> = [];
    if (windows) {
      for (let wy = 10; wy < h - 8; wy += 9) {
        for (let wx = 5; wx < w - 5; wx += 8) {
          if (rnd() > 0.83) wins.push([x + wx, wy]);
        }
      }
    }
    out.push({ x, w, h, windows: wins, antenna: tall && rnd() > 0.4 });
    x += w + Math.floor(rnd() * 6);
  }
  return out;
}

/**
 * Fallback banner art (DESIGN.md §8): gradient from the server colour,
 * light noise and a generated city skyline. No game art is used.
 */
export const ServerArt = memo(function ServerArt({ seed, color, bannerUrl, className, kenBurns, compact }: ServerArtProps) {
  const [broken, setBroken] = useState(false);
  const W = 1600;
  const H = 900;
  const layers = useMemo(
    () => ({
      far: skyline(seed, 1, W, 90, 220, false),
      mid: skyline(seed, 2, W, 120, 300, !compact),
      near: skyline(seed, 3, W, 60, 170, !compact),
    }),
    [seed, compact],
  );
  const gid = `g${useId().replace(/:/g, "")}`;
  const horizon = H * 0.72;
  const { stars, beams, sunX } = useMemo(() => {
    const rnd = seededRandom(`${seed}:sky`);
    return {
      stars: Array.from({ length: 70 }, () => [rnd() * W, rnd() * horizon * 0.55, 0.6 + rnd() * 0.9, 0.15 + rnd() * 0.45] as const),
      beams: Array.from({ length: 3 }, () => [200 + rnd() * 1200, (rnd() - 0.5) * 700] as const),
      sunX: 0.45 + rnd() * 0.3,
    };
  }, [seed, horizon]);

  if (bannerUrl && !broken) {
    return (
      <div className={cn("absolute inset-0 overflow-hidden", className)}>
        <img
          src={bannerUrl}
          alt=""
          onError={() => setBroken(true)}
          className={cn("size-full object-cover", kenBurns && "animate-ken-burns")}
        />
      </div>
    );
  }

  return (
    <div className={cn("absolute inset-0 overflow-hidden bg-bg", className)} aria-hidden>
      <svg
        viewBox={`0 0 ${W} ${H}`}
        preserveAspectRatio="xMidYMax slice"
        className={cn("absolute inset-0 size-full origin-[60%_70%]", kenBurns && "animate-ken-burns will-change-transform")}
      >
        <defs>
          <linearGradient id={`${gid}-sky`} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#07080B" />
            <stop offset="0.35" stopColor={withAlpha(color, 0.12)} />
            <stop offset="0.68" stopColor={withAlpha(color, 0.42)} />
            <stop offset="0.74" stopColor={withAlpha(color, 0.55)} />
            <stop offset="1" stopColor="#07080B" />
          </linearGradient>
          <radialGradient id={`${gid}-sun`} cx={sunX} cy="0.74" r="0.5">
            <stop offset="0" stopColor={withAlpha(color, 0.9)} />
            <stop offset="0.2" stopColor={withAlpha(color, 0.4)} />
            <stop offset="0.6" stopColor={withAlpha(color, 0.08)} />
            <stop offset="1" stopColor={withAlpha(color, 0)} />
          </radialGradient>
          <radialGradient id={`${gid}-red`} cx="0.08" cy="0.86" r="0.42">
            <stop offset="0" stopColor="rgba(255,45,85,0.38)" />
            <stop offset="1" stopColor="rgba(255,45,85,0)" />
          </radialGradient>
          <radialGradient id={`${gid}-blue`} cx="0.96" cy="0.82" r="0.4">
            <stop offset="0" stopColor="rgba(47,123,255,0.32)" />
            <stop offset="1" stopColor="rgba(47,123,255,0)" />
          </radialGradient>
          <linearGradient id={`${gid}-haze`} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor={withAlpha(color, 0)} />
            <stop offset="1" stopColor={withAlpha(color, 0.4)} />
          </linearGradient>
          <linearGradient id={`${gid}-beam`} x1="0" y1="1" x2="0" y2="0">
            <stop offset="0" stopColor={withAlpha(color, 0.32)} />
            <stop offset="1" stopColor={withAlpha(color, 0)} />
          </linearGradient>
          <linearGradient id={`${gid}-reflect`} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#EDEFF4" stopOpacity="0.5" />
            <stop offset="1" stopColor="#EDEFF4" stopOpacity="0" />
          </linearGradient>
          <mask id={`${gid}-fade`}>
            <rect x={0} y={horizon + 70} width={W} height={H - horizon} fill={`url(#${gid}-reflect)`} />
          </mask>
          {!compact && (
            <filter id={`${gid}-soft`} x="-5%" y="-5%" width="110%" height="110%">
              <feGaussianBlur stdDeviation="2.2" />
            </filter>
          )}
        </defs>

        <rect width={W} height={H} fill={`url(#${gid}-sky)`} />
        <rect width={W} height={H} fill={`url(#${gid}-sun)`} />

        {/* stars */}
        {!compact && (
          <g fill="#EDEFF4">
            {stars.map(([x, y, r, o], i) => (
              <circle key={i} cx={x} cy={y} r={r} opacity={o} />
            ))}
          </g>
        )}

        {/* searchlight beams */}
        {!compact && (
          <g style={{ mixBlendMode: "screen" }}>
            {beams.map(([x, a], i) => (
              <polygon
                key={i}
                points={`${x - 3},${horizon - 120} ${x + 3},${horizon - 120} ${x + a + 70},0 ${x + a - 70},0`}
                fill={`url(#${gid}-beam)`}
                opacity={0.55}
              />
            ))}
          </g>
        )}

        {/* far skyline */}
        <g fill={withAlpha(color, 0.18)}>
          {layers.far.map((b, i) => (
            <rect key={i} x={b.x} y={horizon - b.h - 40} width={b.w} height={b.h + 40} />
          ))}
        </g>
        <rect x={0} y={horizon - 200} width={W} height={200} fill={`url(#${gid}-haze)`} />

        {/* mid skyline with lit windows */}
        <g>
          {layers.mid.map((b, i) => (
            <g key={i}>
              <rect x={b.x} y={horizon - b.h} width={b.w} height={b.h + 20} fill="#0B0D12" />
              <rect x={b.x} y={horizon - b.h} width={b.w} height={1.5} fill={withAlpha(color, 0.5)} />
              {b.antenna && (
                <>
                  <rect x={b.x + b.w / 2 - 1} y={horizon - b.h - 34} width={2} height={34} fill="#0B0D12" />
                  <circle cx={b.x + b.w / 2} cy={horizon - b.h - 36} r={2.2} fill="#FF2D55" />
                </>
              )}
              {b.windows.map(([wx, wy], j) => (
                <rect key={j} x={wx} y={horizon - b.h + wy} width={3} height={4} fill={withAlpha(j % 5 === 0 ? "#2F7BFF" : color, 0.85)} />
              ))}
            </g>
          ))}
        </g>

        {/* near skyline */}
        <g fill="#08090D">
          {layers.near.map((b, i) => (
            <rect key={i} x={b.x} y={horizon - b.h + 70} width={b.w} height={b.h} />
          ))}
        </g>

        {/* wet street: ground, glow line, blurred reflection of the skyline glow */}
        <rect x={0} y={horizon + 70} width={W} height={H - horizon} fill="#07080B" />
        {!compact && (
          <g mask={`url(#${gid}-fade)`} filter={`url(#${gid}-soft)`}>
            <rect x={0} y={horizon + 70} width={W} height={H - horizon} fill={withAlpha(color, 0.22)} />
            {layers.mid.map((b, i) =>
              b.windows.slice(0, 6).map(([wx, wy], j) => (
                <rect
                  key={`${i}-${j}`}
                  x={wx - 1}
                  y={horizon + 72 + (wy % 60) * 1.4}
                  width={5}
                  height={18}
                  fill={withAlpha(j % 5 === 0 ? "#2F7BFF" : color, 0.55)}
                />
              )),
            )}
          </g>
        )}
        <rect x={0} y={horizon + 68} width={W} height={2} fill={withAlpha(color, 0.5)} />
        <rect width={W} height={H} fill={`url(#${gid}-red)`} />
        <rect width={W} height={H} fill={`url(#${gid}-blue)`} />
      </svg>
      <div
        className="absolute inset-0 opacity-[0.07] mix-blend-overlay"
        style={{ backgroundImage: NOISE, backgroundSize: "180px 180px" }}
      />
    </div>
  );
});
