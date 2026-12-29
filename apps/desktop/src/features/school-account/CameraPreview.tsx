import type { ReactNode, Ref } from 'react'
import clsx from 'clsx'
import { t } from '@app/i18n'
import styles from './camera-preview.module.scss'

interface CameraPreviewProps {
  ref: Ref<HTMLVideoElement>
  className?: string
  children?: ReactNode
}

/** Shared preview surface; each reader owns its decoding and overlays. */
export function CameraPreview({ ref, className, children }: CameraPreviewProps) {
  return (
    <div className={clsx(styles.cameraPreview, className)}>
      <video
        ref={ref}
        autoPlay
        playsInline
        muted
        aria-label={t('cameraPreview.cameraPreview')}
      />
      {children}
    </div>
  )
}
