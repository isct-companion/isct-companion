import { forwardRef, type ReactNode } from "react";
import { t } from "../../i18n";
import styles from "./camera-preview.module.scss";
import clsx from "clsx";

/** Shared preview surface; each reader owns its decoding and overlays. */
export const CameraPreview = forwardRef<
  HTMLVideoElement,
  { children?: ReactNode; className?: string }
>(function CameraPreview({ children, className = "" }, ref) {
  return (
    <div className={clsx(styles.cameraPreview, className)}>
      <video
        ref={ref}
        autoPlay
        playsInline
        muted
        aria-label={t("cameraPreview.cameraPreview")}
      />
      {children}
    </div>
  );
});
