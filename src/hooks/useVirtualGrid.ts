import { useLayoutEffect, useRef, useState, type RefObject } from "react";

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
  const visibleCount = Math.ceil(params.viewportHeight / rowHeight) + 1;
  // Never past the last screen: a filter leaves the page scrolled below the end of a shorter list,
  // which drew nothing, under a spacer that kept the page as long as before
  const firstVisible = Math.min(
    Math.max(0, Math.floor(params.scrollTop / rowHeight)),
    Math.max(0, totalRows - visibleCount)
  );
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
 * Small lists render untouched; large libraries (500–2,000+ titles) only mount visible rows
 * from the very first render (never flashing all items on mount).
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

  // Seed viewportHeight from window.innerHeight so itemCount > threshold virtualizes on frame 1
  const initialViewport =
    typeof window !== "undefined" ? Math.max(320, window.innerHeight) : 900;

  const [metrics, setMetrics] = useState({
    scrollTop: 0,
    viewportHeight: initialViewport,
    columns: 4,
    rowHeight: estimatedRowHeight,
  });

  // Track last measured width/columns so rowHeight is only resampled when layout actually changes,
  // avoiding ResizeObserver feedback loops across tiles with varying subtitle lines.
  const layoutKeyRef = useRef("");

  useLayoutEffect(() => {
    if (itemCount <= threshold) {
      setMetrics((prev) =>
        prev.scrollTop === 0 ? prev : { ...prev, scrollTop: 0 }
      );
      return;
    }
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
      const scrollerRect = scroller.getBoundingClientRect();
      const layoutKey = `${Math.round(scrollerRect.width)}:${cols}`;
      const layoutChanged = layoutKeyRef.current !== layoutKey;
      layoutKeyRef.current = layoutKey;

      let sampledRowHeight = 0;
      if (layoutChanged) {
        const count = Math.min(grid.children.length, cols * 2);
        for (let i = 0; i < count; i++) {
          const child = grid.children[i] as HTMLElement | undefined;
          const h = child ? child.getBoundingClientRect().height : 0;
          if (h > sampledRowHeight) sampledRowHeight = h;
        }
      }

      // Measure against the stable outer wrapper so the dynamic top spacer never shifts the offset.
      const anchor =
        wrapperRef?.current ??
        (grid.parentElement && grid.parentElement !== scroller ? grid.parentElement : null);
      const gridOffsetTop = anchor
        ? Math.max(0, anchor.getBoundingClientRect().top - scrollerRect.top + scroller.scrollTop)
        : 0;
      const relScrollTop = Math.max(0, scroller.scrollTop - gridOffsetTop);
      const vh = scroller.clientHeight > 0 ? scroller.clientHeight : initialViewport;

      setMetrics((prev) => {
        const nextRowHeight =
          sampledRowHeight > 40
            ? Math.round(sampledRowHeight + rowGap)
            : layoutChanged
              ? estimatedRowHeight
              : prev.rowHeight;
        if (
          prev.scrollTop === relScrollTop &&
          prev.viewportHeight === vh &&
          prev.columns === cols &&
          Math.abs(prev.rowHeight - nextRowHeight) < 2
        ) {
          return prev;
        }
        return {
          scrollTop: relScrollTop,
          viewportHeight: vh,
          columns: cols,
          rowHeight: nextRowHeight,
        };
      });
    };

    const schedule = () => {
      if (!rafId) rafId = window.requestAnimationFrame(measure);
    };

    measure();
    scroller.addEventListener("scroll", schedule, { passive: true });
    // Observe ONLY the scroll container (never the virtualized grid whose height changes on slice)
    const ro = new ResizeObserver(schedule);
    ro.observe(scroller);

    return () => {
      if (rafId) window.cancelAnimationFrame(rafId);
      scroller.removeEventListener("scroll", schedule);
      ro.disconnect();
    };
  }, [scrollRef, gridRef, wrapperRef, itemCount, estimatedRowHeight, threshold, initialViewport]);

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

/**
 * The same for a row that goes sideways, whose tiles are all `pitch` pixels apart after `start`: the carousel drew two
 * thousand covers at once (JAQ-02).
 */
export function useVirtualRow(options: {
  scrollRef: RefObject<HTMLElement | null>;
  itemCount: number;
  pitch: number;
  start: number;
  threshold?: number;
  overscan?: number;
}): VirtualWindow {
  const { scrollRef, itemCount, pitch, start, threshold = 60, overscan = 8 } = options;
  const [view, setView] = useState({
    first: 0,
    width: typeof window !== "undefined" ? Math.max(320, window.innerWidth) : 1600,
  });

  useLayoutEffect(() => {
    const scroller = scrollRef.current;
    if (itemCount <= threshold || !scroller) return;
    let frame = 0;
    const measure = () => {
      frame = 0;
      const first = Math.max(0, Math.floor((scroller.scrollLeft - start) / pitch));
      const width = scroller.clientWidth || view.width;
      setView((was) => (was.first === first && was.width === width ? was : { first, width }));
    };
    const schedule = () => {
      if (!frame) frame = window.requestAnimationFrame(measure);
    };
    measure();
    scroller.addEventListener("scroll", schedule, { passive: true });
    const resized = new ResizeObserver(schedule);
    resized.observe(scroller);
    return () => {
      if (frame) window.cancelAnimationFrame(frame);
      scroller.removeEventListener("scroll", schedule);
      resized.disconnect();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scrollRef, itemCount, pitch, start, threshold]);

  return computeVirtualWindow({
    itemCount,
    columns: 1,
    rowHeight: pitch,
    scrollTop: view.first * pitch,
    viewportHeight: view.width,
    threshold,
    overscanRows: overscan,
  });
}
