import React, { useEffect, useState } from "react";

interface CoverArtProps {
  src: string;
  alt: string;
  onError?: () => void;
  /** Remote catalog covers: load lazily and without a referrer. */
  remote?: boolean;
}

/**
 * Fills a square tile with a cover. Square art (Switch eShop icons) is shown edge to edge;
 * other shapes (Nintendo 64 boxes are wide) are shown whole over a blurred copy of themselves
 * instead of being cropped.
 */
export const CoverArt: React.FC<CoverArtProps> = ({ src, alt, onError, remote }) => {
  const [wide, setWide] = useState(false);
  useEffect(() => setWide(false), [src]);

  const common = {
    src,
    draggable: false,
    onError,
    ...(remote
      ? { loading: "lazy" as const, decoding: "async" as const, referrerPolicy: "no-referrer" as const }
      : {}),
  };

  if (!wide) {
    return (
      <img
        {...common}
        alt={alt}
        onLoad={(e) => {
          const img = e.currentTarget;
          if (img.naturalWidth && img.naturalHeight) {
            setWide(Math.abs(img.naturalWidth / img.naturalHeight - 1) > 0.12);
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
      <img {...common} alt={alt} className="relative w-full h-full object-contain drop-shadow-xl" />
    </>
  );
};
