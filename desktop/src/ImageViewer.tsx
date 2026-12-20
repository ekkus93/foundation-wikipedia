import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import {
  anchoredPan, clampPan, clampZoom, fittedSize, stepZoom, toggleZoom, viewerKeyAction, viewerLabel, wheelZoom,
  MIN_ZOOM, type ClickedImage, type Offset, type Size,
} from "./imageZoom";

/** REM-014.3: a modal viewer for one article image, so small diagram labels
 * can be read. It reuses the image's own `src` (a pack or Wikimedia image the
 * article frame already shows), so opening it makes no request of its own.
 * Zoom changes the image's drawn size rather than scaling a bitmap, so an
 * SVG stays sharp. Pure logic lives in imageZoom.ts. */
export default function ImageViewer({ image, onClose }: { image: ClickedImage; onClose: () => void }) {
  const dialog = useRef<HTMLDivElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const opener = useRef<Element | null>(null);
  const [zoom, setZoom] = useState(MIN_ZOOM);
  const [pan, setPan] = useState<Offset>({ x: 0, y: 0 });
  const [viewport, setViewport] = useState<Size>({ width: 0, height: 0 });
  const [natural, setNatural] = useState<Size>({ width: image.width, height: image.height });
  const [failed, setFailed] = useState(false);
  const drag = useRef<{ id: number; x: number; y: number; pan: Offset } | null>(null);
  const label = viewerLabel(image);
  const vector = /\.svg(?:[?#/]|$)/i.test(image.src) || natural.width === 0;
  const fitted = fittedSize(natural, viewport, vector, 2, { width: image.shownWidth, height: image.shownHeight });

  // Focus moves into the dialog and returns to what opened it (the article
  // frame) on close.
  useEffect(() => {
    opener.current = document.activeElement;
    dialog.current?.focus();
    return () => {
      const target = opener.current;
      if (target instanceof HTMLElement && target.isConnected) target.focus();
    };
  }, []);

  useLayoutEffect(() => {
    const element = stage.current;
    if (!element) return;
    const measure = () => setViewport({ width: element.clientWidth, height: element.clientHeight });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  function apply(nextZoom: number, nextPan: Offset) {
    const z = clampZoom(nextZoom);
    setZoom(z);
    setPan(clampPan(nextPan, z, viewport, fitted));
  }
  function zoomTo(nextZoom: number, anchor: Offset = { x: 0, y: 0 }) {
    const z = clampZoom(nextZoom);
    apply(z, anchoredPan(pan, zoom, z, anchor));
  }
  function anchorOf(clientX: number, clientY: number): Offset {
    const box = stage.current?.getBoundingClientRect();
    return box ? { x: clientX - (box.left + box.width / 2), y: clientY - (box.top + box.height / 2) } : { x: 0, y: 0 };
  }

  // A wheel listener must be non-passive to stop the page scrolling behind.
  const wheel = useRef<(event: WheelEvent) => void>(() => {});
  wheel.current = (event) => {
    event.preventDefault();
    zoomTo(wheelZoom(zoom, event.deltaY), anchorOf(event.clientX, event.clientY));
  };
  useEffect(() => {
    const element = stage.current;
    if (!element) return;
    const onWheel = (event: WheelEvent) => wheel.current(event);
    element.addEventListener("wheel", onWheel, { passive: false });
    return () => element.removeEventListener("wheel", onWheel);
  }, []);

  function onKeyDown(event: KeyboardEvent) {
    if (event.key === "Tab") {
      const items = [...(dialog.current?.querySelectorAll<HTMLElement>("button:not([disabled])") ?? [])];
      if (items.length === 0) return;
      const first = items[0];
      const last = items[items.length - 1];
      const active = document.activeElement;
      if (event.shiftKey && (active === first || active === dialog.current)) { event.preventDefault(); last.focus(); }
      else if (!event.shiftKey && active === last) { event.preventDefault(); first.focus(); }
      return;
    }
    const action = viewerKeyAction(event.key, { ctrl: event.ctrlKey, alt: event.altKey, meta: event.metaKey });
    if (!action) return;
    event.preventDefault();
    event.stopPropagation();
    if (action.kind === "close") onClose();
    else if (action.kind === "zoom-in") zoomTo(stepZoom(zoom, "in"));
    else if (action.kind === "zoom-out") zoomTo(stepZoom(zoom, "out"));
    else if (action.kind === "reset") apply(MIN_ZOOM, { x: 0, y: 0 });
    else apply(zoom, { x: pan.x + action.dx, y: pan.y + action.dy });
  }

  function onPointerDown(event: PointerEvent) {
    if (event.button !== 0 || zoom <= MIN_ZOOM) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { id: event.pointerId, x: event.clientX, y: event.clientY, pan };
  }
  function onPointerMove(event: PointerEvent) {
    const d = drag.current;
    if (!d || d.id !== event.pointerId) return;
    apply(zoom, { x: d.pan.x + event.clientX - d.x, y: d.pan.y + event.clientY - d.y });
  }
  function onPointerEnd(event: PointerEvent) {
    if (drag.current?.id === event.pointerId) drag.current = null;
  }

  const percent = Math.round(zoom * 100);
  return (
    <div className="image-viewer-backdrop">
      <div ref={dialog} className="image-viewer" role="dialog" aria-modal="true" aria-label={label} tabIndex={-1} onKeyDown={onKeyDown}>
        <div className="image-viewer-bar">
          <div className="image-viewer-controls" role="group" aria-label="Zoom">
            <button type="button" aria-label="Zoom out" disabled={zoom <= MIN_ZOOM} onClick={() => zoomTo(stepZoom(zoom, "out"))}>−</button>
            <span className="image-viewer-level" aria-live="polite">{percent}%</span>
            <button type="button" aria-label="Zoom in" onClick={() => zoomTo(stepZoom(zoom, "in"))}>+</button>
            <button type="button" aria-label="Reset zoom to fit" disabled={zoom <= MIN_ZOOM} onClick={() => apply(MIN_ZOOM, { x: 0, y: 0 })}>Fit</button>
          </div>
          <button type="button" className="image-viewer-close" aria-label="Close image viewer" onClick={onClose}>Close</button>
        </div>
        <div
          ref={stage}
          className={`image-viewer-stage${zoom > MIN_ZOOM ? " image-viewer-zoomed" : ""}`}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerEnd}
          onPointerCancel={onPointerEnd}
          onDoubleClick={(event) => {
            const z = toggleZoom(zoom);
            if (z === MIN_ZOOM) apply(MIN_ZOOM, { x: 0, y: 0 });
            else zoomTo(z, anchorOf(event.clientX, event.clientY));
          }}
        >
          {failed ? (
            <p className="image-viewer-error" role="status">This image could not be shown.</p>
          ) : (
            <img
              src={image.src}
              alt={image.alt}
              draggable={false}
              className="image-viewer-image"
              style={{
                width: fitted.width * zoom || undefined,
                height: fitted.height * zoom || undefined,
                transform: `translate(-50%, -50%) translate(${pan.x}px, ${pan.y}px)`,
              }}
              onLoad={(event) => {
                const { naturalWidth, naturalHeight } = event.currentTarget;
                if (naturalWidth > 0 && naturalHeight > 0) setNatural({ width: naturalWidth, height: naturalHeight });
              }}
              onError={() => setFailed(true)}
            />
          )}
        </div>
        {(image.caption || image.alt) && (
          <div className="image-viewer-caption">
            {image.caption && <p>{image.caption}</p>}
            {image.alt && image.alt !== image.caption && <p className="image-viewer-alt">Description: {image.alt}</p>}
          </div>
        )}
        <p className="image-viewer-hint">Scroll or + / − to zoom, drag or arrow keys to move, 0 to fit, Esc to close.</p>
      </div>
    </div>
  );
}
