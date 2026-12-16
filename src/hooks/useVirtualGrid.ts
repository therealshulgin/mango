import { useEffect, useState, type RefObject } from "react";

export interface VirtualWindow {
  virtualized: boolean;
  startIndex: number;
  endIndex: number;
  topSpacerPx: number;
  bottomSpacerPx: number;
  columns: number;
  rowHeight: number;
}

/** Pure row-window calculation shared by virtualized grids and unit tests. */
export function computeVirtualWindow(params: {
  itemCount: number;
  columns: number;
  rowHeight: number;
  scrollTop: number;
  viewportHeight: number;
  threshold?: number;
  overscanRows?: number;
}): VirtualWindow {
  const columns = Math.max(1, Math.floor(params.columns));
  const rowHeight = Math.max(40, Math.floor(params.rowHeight));
  const threshold = params.threshold ?? 60;
  const overscanRows = params.overscanRows ?? 2;

  if (params.itemCount <= threshold || params.viewportHeight <= 0) {
    return {
      virtualized: false,
      startIndex: 0,
      endIndex: params.itemCount,
      topSpacerPx: 0,
      bottomSpacerPx: 0,
      columns,
      rowHeight,
    };
  }

  const totalRows = Math.ceil(params.itemCount / columns);
  const firstVisible = Math.max(0, Math.floor(params.scrollTop / rowHeight));
  const visibleCount = Math.ceil(params.viewportHeight / rowHeight) + 1;
  const startRow = Math.max(0, firstVisible - overscanRows);
  const endRow = Math.min(totalRows, firstVisible + visibleCount + overscanRows);

  const startIndex = startRow * columns;
  const endIndex = Math.min(params.itemCount, endRow * columns);
  const topSpacerPx = startRow * rowHeight;
  const bottomSpacerPx = Math.max(0, (totalRows - endRow) * rowHeight);

  return {
    virtualized: true,
    startIndex,
    endIndex,
    topSpacerPx,
    bottomSpacerPx,
    columns,
    rowHeight,
  };
}

/**
 * Lightweight zero-dependency row virtualizer for CSS Grid lists with 60+ items.
 * Small lists render untouched; large libraries (500–2,000+ titles) only mount visible rows.
 */
export function useVirtualGrid(options: {
  scrollRef: RefObject<HTMLElement | null>;
  gridRef: RefObject<HTMLElement | null>;
  wrapperRef?: RefObject<HTMLElement | null>;
  itemCount: number;
  estimatedRowHeight: number;
  threshold?: number;
  overscanRows?: number;
}): VirtualWindow {
  const {
    scrollRef,
    gridRef,
    wrapperRef,
    itemCount,
    estimatedRowHeight,
    threshold = 60,
    overscanRows = 2,
  } = options;

  const [metrics, setMetrics] = useState({
    scrollTop: 0,
    viewportHeight: 0,
    columns: 4,
    rowHeight: estimatedRowHeight,
  });

  useEffect(() => {
    if (itemCount <= threshold) return;
    const scroller = scrollRef.current;
    const grid = gridRef.current;
    if (!scroller || !grid) return;

    let rafId = 0;
    const measure = () => {
      rafId = 0;
      const style = window.getComputedStyle(grid);
      const cols = Math.max(
        1,
        style.gridTemplateColumns.split(" ").filter(Boolean).length
      );
      const rowGap = parseFloat(style.rowGap || "0") || 0;
      const firstTile = grid.firstElementChild as HTMLElement | null;
      const measuredTile = firstTile ? firstTile.getBoundingClientRect().height : 0;
      const nextRowHeight =
        measuredTile > 40 ? Math.round(measuredTile + rowGap) : estimatedRowHeight;

      const scrollerRect = scroller.getBoundingClientRect();
      // Measure against the stable outer wrapper so the dynamic top spacer never shifts the offset.
      const anchor =
        wrapperRef?.current ??
        (grid.parentElement && grid.parentElement !== scroller ? grid.parentElement : null);
      const gridOffsetTop = anchor
        ? Math.max(0, anchor.getBoundingClientRect().top - scrollerRect.top + scroller.scrollTop)
        : 0;
      const relScrollTop = Math.max(0, scroller.scrollTop - gridOffsetTop);
      const vh = scroller.clientHeight;

      setMetrics((prev) =>
        prev.scrollTop === relScrollTop &&
        prev.viewportHeight === vh &&
        prev.columns === cols &&
        Math.abs(prev.rowHeight - nextRowHeight) < 2
          ? prev
          : {
              scrollTop: relScrollTop,
              viewportHeight: vh,
              columns: cols,
              rowHeight: nextRowHeight,
            }
      );
    };

    const schedule = () => {
      if (!rafId) rafId = window.requestAnimationFrame(measure);
    };

    measure();
    scroller.addEventListener("scroll", schedule, { passive: true });
    const ro = new ResizeObserver(schedule);
    ro.observe(scroller);
    ro.observe(grid);

    return () => {
      if (rafId) window.cancelAnimationFrame(rafId);
      scroller.removeEventListener("scroll", schedule);
      ro.disconnect();
    };
  }, [scrollRef, gridRef, wrapperRef, itemCount, estimatedRowHeight, threshold]);

  return computeVirtualWindow({
    itemCount,
    columns: metrics.columns,
    rowHeight: metrics.rowHeight,
    scrollTop: metrics.scrollTop,
    viewportHeight: metrics.viewportHeight,
    threshold,
    overscanRows,
  });
}
