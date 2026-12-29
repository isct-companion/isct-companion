import { useCallback, useEffect, useRef, useState, type ComponentProps } from 'react'
import { schoolSessions } from '@app/api/school-session'
import { lmsFileUrl } from './files'
import { FileTile } from './LmsIcon'
import styles from './lms.module.scss'

const signedIn = () => schoolSessions.get('science')?.state === 'normal'

/** Whether a picture could not be loaded, and what says so. It may be tried
 * again when the LMS account turns `normal`: a sign-in finished, or what
 * stood in its way was cleared. */
export function useLostPicture() {
  const [lost, setLost] = useState(false)
  // Outlives the effect, which stops while the page is hidden: the person
  // signs in from Settings.
  const before = useRef(false)
  useEffect(() => {
    if (!lost) return
    const check = () => {
      const now = signedIn()
      if (now && !before.current) setLost(false)
      before.current = now
    }
    check()
    return schoolSessions.subscribe(check)
  }, [lost])
  const onLost = useCallback(() => {
    before.current = signedIn()
    setLost(true)
  }, [])
  return [lost, onLost] as const
}

interface CoursePictureProps extends Omit<ComponentProps<'img'>, 'src' | 'onError'> {
  source: string
  courseId: string
  onLost: () => void
}

/** A picture file of a course, loaded when it comes near the screen. Core's
 * file scheme answers it from the course folder or downloads it, within the
 * automatic download limit. */
export function CoursePicture({
  source,
  courseId,
  onLost,
  onLoad,
  ...shown
}: CoursePictureProps) {
  const [loading, setLoading] = useState(true)
  return (
    <img
      {...shown}
      data-loading={loading || undefined}
      loading="lazy"
      decoding="async"
      src={lmsFileUrl(source, courseId)}
      onLoad={(event) => {
        setLoading(false)
        onLoad?.(event)
      }}
      onError={onLost}
    />
  )
}

interface PictureTileProps {
  source: string
  courseId: string
}

/** A picture file's tile: the picture over the file's icon, which shows until
 * the picture is loaded and when it cannot be. */
export function PictureTile({ source, courseId }: PictureTileProps) {
  const [lost, onLost] = useLostPicture()
  return (
    <FileTile family="image">
      {!lost && (
        <CoursePicture
          className={styles.lmsThumbnail}
          alt=""
          source={source}
          courseId={courseId}
          onLost={onLost}
        />
      )}
    </FileTile>
  )
}
