import React, { useState } from "react";

interface CoverArtProps {
  /** Tried in order: the light thumbnail first, then the full image. */
  sources: string[];
  alt: string;
  /** Every source failed to load. */
  onError?: () => void;
  /** Remote catalog covers: decoded off the main thread and fetched without a referrer. */
  remote?: boolean;
}

/**
 * Fills a square tile with a cover. Square art (Switch eShop icons) is shown edge to edge;
 * other shapes (Nintendo 64 boxes are wide) are shown whole over a blurred copy of themselves
 * instead of being cropped.
 */
export const CoverArt: React.FC<CoverArtProps> = ({ sources, alt, onError, remote }) => {
  const list = sources.join("\n");
  // How many sources failed, and which one turned out wide: both belong to the current list
  const [failed, setFailed] = useState({ list, count: 0 });
  const [wideSrc, setWideSrc] = useState<string | null>(null);
  const count = failed.list === list ? failed.count : 0;
  const src = sources[count];
  if (!src) return null;
  const wide = wideSrc === src;

  const handleError = () => {
    setFailed({ list, count: count + 1 });
    if (count + 1 >= sources.length) onError?.();
  };

  const common = {
    src,
    draggable: false,
    ...(remote ? { decoding: "async" as const, referrerPolicy: "no-referrer" as const } : {}),
  };

  if (!wide) {
    return (
      <img
        {...common}
        alt={alt}
        onError={handleError}
        onLoad={(e) => {
          const img = e.currentTarget;
          if (
            img.naturalWidth &&
            img.naturalHeight &&
            Math.abs(img.naturalWidth / img.naturalHeight - 1) > 0.12
          ) {
            setWideSrc(src);
          }
        }}
        className="w-full h-full object-cover"
      />
    );
  }
  return (
    <>
      <img
        {...common}
        alt=""
        aria-hidden="true"
        className="absolute inset-0 w-full h-full object-cover blur-xl scale-110 opacity-70"
      />
      <img
        {...common}
        alt={alt}
        onError={handleError}
        className="relative w-full h-full object-contain drop-shadow-xl"
      />
    </>
  );
};
