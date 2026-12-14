import React from "react";
import mangoLogo from "../assets/mango-logo.png";

interface BrandProps {
  subtitle: string;
  /** In the top bar, whose buttons come first: the logo alone in a narrow window. */
  inBar?: boolean;
}

/** Mango's logo and name, with a line under the name. */
export const Brand: React.FC<BrandProps> = ({ subtitle, inBar }) => (
  <div className="flex items-center gap-2.5">
    <img
      src={mangoLogo}
      alt="Mango"
      draggable={false}
      className="w-10 h-10 object-contain drop-shadow-md select-none"
    />
    <div className={`leading-tight whitespace-nowrap ${inBar ? "hidden min-[1200px]:block" : ""}`}>
      <div className="font-bold text-base tracking-tight">Mango</div>
      <div
        className="text-[11px] font-medium tabular-nums"
        style={{ color: "var(--text-muted)" }}
      >
        {subtitle}
      </div>
    </div>
  </div>
);
