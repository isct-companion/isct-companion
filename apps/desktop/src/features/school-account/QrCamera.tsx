import { useEffect, useEffectEvent, useState } from 'react'
import { Stack, Text } from '@mantine/core'
import { ErrorBanner, Modal } from '@app/components/ui'
import { t } from '@app/i18n'
import { CameraPreview } from './CameraPreview'

interface QrCameraProps {
  onClose: () => void
  onRead: (raw: string) => void
}

export function QrCamera({ onClose, onRead }: QrCameraProps) {
  const [video, setVideo] = useState<HTMLVideoElement | null>(null)
  const [error, setError] = useState('')
  const [attempt, setAttempt] = useState(0)
  const read = useEffectEvent(onRead)
  useEffect(() => {
    if (!video) return
    let disposed = false
    let controls: { stop: () => void } | undefined
    const stop = () => {
      disposed = true
      controls?.stop()
    }
    const visibility = () => {
      if (document.hidden) {
        stop()
        setError(t('settings.matrixCamera.cameraScanStoppedWhileThe'))
      }
    }
    document.addEventListener('visibilitychange', visibility)
    setError('')
    void import('@zxing/browser')
      .then(async ({ BrowserQRCodeReader }) => {
        if (disposed) return
        const active = await new BrowserQRCodeReader().decodeFromVideoDevice(
          undefined,
          video,
          (result, _error, active) => {
            if (disposed || !result) return
            active.stop()
            disposed = true
            read(result.getText())
          }
        )
        controls = active
        if (disposed) active.stop()
      })
      .catch((reason: unknown) => {
        if (disposed) return
        stop()
        setError(
          reason instanceof DOMException && reason.name === 'NotAllowedError'
            ? t('settings.matrixCamera.cameraAccessWasDeniedAllow')
            : t('qrCamera.theCameraIsUnavailableSelect')
        )
      })
    return () => {
      stop()
      document.removeEventListener('visibilitychange', visibility)
    }
  }, [video, attempt])
  return (
    <Modal
      opened
      onClose={onClose}
      title={t('qrCamera.scanAuthenticatorQRCode')}
      size="lg"
    >
      <Stack gap="space5">
        <Text size="sm">{t('qrCamera.showTheWholeQRCode')}</Text>
        <CameraPreview ref={setVideo} />
        {error && (
          <ErrorBanner onRetry={() => setAttempt((count) => count + 1)}>
            {error}
          </ErrorBanner>
        )}
      </Stack>
    </Modal>
  )
}
