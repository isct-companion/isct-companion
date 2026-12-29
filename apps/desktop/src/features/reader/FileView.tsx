import { lazy, Suspense, type ReactNode } from 'react'
import { Box } from '@mantine/core'
import { useQuery } from '@tanstack/react-query'
import type { Viewer } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { previewOf } from '@app/lib/file-types'
import { localFileUrl } from '@app/api/course-storage'
import { deviceClient } from '@app/api/device-client'
import { ImageView } from './ImageView'
import { ReaderMessage, ReaderTools } from './ReaderPane'
import { useReleaseSource } from './use-release-source'
import styles from './reader.module.scss'

const PdfDocument = lazy(() =>
  import('./PdfDocument').then((m) => ({ default: m.PdfDocument }))
)
const TextDocument = lazy(() =>
  import('./TextDocument').then((m) => ({ default: m.TextDocument }))
)
const ReadableMarkdown = lazy(() =>
  import('./ReadableMarkdown').then((m) => ({ default: m.ReadableMarkdown }))
)

// A component: its text waits for the language, which loads after this module.
function LoadingPreview() {
  return <ReaderMessage>{t('lms.loadingPreview')}</ReaderMessage>
}
const loading = <LoadingPreview />

interface FileViewProps {
  viewer: Viewer
  path: string
  /** The file's name, which picks a text file's highlighting. */
  name: string
  title: string
  /** The file's text when Core already read it; read here otherwise. */
  text?: string
  toolbar: ReactNode
  fallback: ReactNode
  /** An image the webview cannot decode. */
  onBroken?: () => void
}

/**
 * A downloaded file in the reader the way Core says (`Viewer`), for every
 * reader that shows one: course files and past exams alike. `toolbar` sits
 * in the reader's tool slot, or with the PDF's own tools. A viewer the
 * reader does not draw shows `fallback`; so does a file that cannot be read.
 */
export function FileView({
  viewer,
  path,
  name,
  title,
  text,
  toolbar,
  fallback,
  onBroken,
}: FileViewProps) {
  const src = localFileUrl(path)
  if (viewer === 'pdf')
    return (
      <Suspense fallback={loading}>
        <PdfDocument src={src} title={title} fileToolbar={toolbar} />
      </Suspense>
    )
  if (!previewOf(viewer)) return <>{fallback}</>
  const content = () => {
    if (viewer === 'image')
      return <ImageView src={src} title={title} onBroken={onBroken} />
    if (viewer === 'video' || viewer === 'audio')
      return (
        <Box p="spaceGutter">
          <MediaView kind={viewer} src={src} />
        </Box>
      )
    return (
      <TextFile src={src} text={text} fallback={fallback}>
        {(value) => (
          <Suspense fallback={loading}>
            {viewer === 'markdown' ? (
              <ReadableMarkdown text={value} />
            ) : (
              <TextDocument value={value} name={name} />
            )}
          </Suspense>
        )}
      </TextFile>
    )
  }
  return (
    <div className={styles.lmsAttachmentPreview}>
      <ReaderTools>{toolbar}</ReaderTools>
      {content()}
    </div>
  )
}

const readText = async (src: string, signal: AbortSignal) => {
  const response = await fetch(src, { signal })
  if (!response.ok) throw new Error(String(response.status))
  return response.text()
}

interface TextFileProps {
  src: string
  text?: string
  fallback: ReactNode
  children: (text: string) => ReactNode
}

/** A text file's contents: given, or read whole from its local URL (Core
 * keeps text in the reader under its size limit). */
function TextFile({ src, text, fallback, children }: TextFileProps) {
  // Not kept: the file at one address changes when it is downloaded again.
  const { data, isError } = useQuery(
    {
      queryKey: ['text-file', src],
      queryFn: ({ signal }) => readText(src, signal),
      enabled: text === undefined,
      staleTime: 0,
      gcTime: 0,
    },
    deviceClient
  )
  const contents = text ?? data
  if (contents !== undefined) return <>{children(contents)}</>
  return isError ? <>{fallback}</> : loading
}

interface MediaViewProps {
  kind: 'video' | 'audio'
  src: string
}

function MediaView({ kind, src }: MediaViewProps) {
  const media = useReleaseSource<HTMLMediaElement>(src)
  return kind === 'video' ? (
    <video
      ref={media as React.RefObject<HTMLVideoElement>}
      className={styles.video}
      src={src}
      controls
      preload="metadata"
    />
  ) : (
    <Box
      component="audio"
      ref={media as React.RefObject<HTMLAudioElement>}
      display="block"
      w="100%"
      src={src}
      controls
      preload="metadata"
    />
  )
}
