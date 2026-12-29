import {
  AppWindow,
  ArrowLeft,
  ChevronRight,
  Code,
  Copy,
  Download,
  ExternalLink,
  File,
  FileArchive,
  FileCode,
  FileSpreadsheet,
  FileText,
  FileType,
  Folder,
  ImageIcon,
  Link,
  MessagesSquare,
  Music,
  NotebookPen,
  Plus,
  Presentation,
  RefreshCw,
  Share,
  Trash2,
  Upload,
  Video,
  type LucideIcon,
} from 'lucide-react'
import type { ReactNode } from 'react'
import type { FileFamily } from '@app/lib/file-types'
import styles from './lms.module.scss'

/** LMS glyphs, all from lucide (slotledger approach/press-feedback-native). */
const glyphs: Record<
  | FileFamily
  | 'chevron'
  | 'plus'
  | 'refresh'
  | 'back'
  | 'download'
  | 'external'
  | 'open'
  | 'copy'
  | 'share'
  | 'trash'
  | 'upload'
  | 'code',
  LucideIcon
> = {
  pdf: FileText,
  doc: FileText,
  page: FileText,
  slides: Presentation,
  sheet: FileSpreadsheet,
  archive: FileArchive,
  text: FileCode,
  markdown: FileType,
  file: File,
  image: ImageIcon,
  video: Video,
  audio: Music,
  link: Link,
  folder: Folder,
  forum: MessagesSquare,
  note: NotebookPen,
  chevron: ChevronRight,
  plus: Plus,
  refresh: RefreshCw,
  back: ArrowLeft,
  download: Download,
  trash: Trash2,
  upload: Upload,
  code: Code,
  external: ExternalLink,
  open: AppWindow,
  copy: Copy,
  share: Share,
}
export type IconName = keyof typeof glyphs

interface LmsIconProps {
  name: IconName
  size?: number
  className?: string
}

export function LmsIcon({ name, size = 16, className }: LmsIconProps) {
  const Glyph = glyphs[name]
  return <Glyph className={className} size={size} aria-hidden="true" focusable="false" />
}

interface FileTileProps {
  family: FileFamily
  large?: boolean
  children?: ReactNode
}

/** Tinted tile of a file's row, or of the card about it (`large`);
 * `data-family` selects the tint in CSS. `children` lie over the icon. */
export function FileTile({ family, large, children }: FileTileProps) {
  return (
    <span
      className={styles.lmsFileTile}
      data-family={family}
      data-large={large || undefined}
      aria-hidden="true"
    >
      <LmsIcon name={family} size={large ? 20 : 16} />
      {children}
    </span>
  )
}
