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
  Minus,
  Music,
  NotebookPen,
  Plus,
  Presentation,
  RefreshCw,
  Search,
  Share,
  Trash2,
  Upload,
  Video,
  X,
  type LucideIcon,
} from "lucide-react";
import type { ReactNode } from "react";
import type { FileFamily } from "../../lib/file-types";
import styles from "./lms.module.scss";

/** LMS glyphs, all from lucide (slotledger approach/press-feedback-native). */
const glyphs: Record<
  | FileFamily
  | "chevron"
  | "plus"
  | "minus"
  | "close"
  | "search"
  | "refresh"
  | "back"
  | "download"
  | "external"
  | "open"
  | "copy"
  | "share"
  | "trash"
  | "upload"
  | "code",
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
  minus: Minus,
  close: X,
  search: Search,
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
};
export type IconName = keyof typeof glyphs;

export function LmsIcon({
  name,
  size = 16,
  className,
}: {
  name: IconName;
  size?: number;
  className?: string;
}) {
  const Glyph = glyphs[name];
  return (
    <Glyph
      className={className}
      size={size}
      strokeWidth={1.75}
      aria-hidden="true"
      focusable="false"
    />
  );
}

/** Tinted tile for an outline row or an attachment card; `data-family` selects
 * the tint in CSS. `children` lie over the icon. */
export function FileTile({
  family,
  children,
}: {
  family: FileFamily;
  children?: ReactNode;
}) {
  return (
    <span
      className={styles.lmsFileTile}
      data-family={family}
      aria-hidden="true"
    >
      <LmsIcon name={family} size={18} />
      {children}
    </span>
  );
}
