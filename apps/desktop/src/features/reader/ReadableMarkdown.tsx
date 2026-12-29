import { useMemo } from 'react'
import { readableMarkdown } from '@app/lib/markdown-math'
import { MarkdownDocument } from './MarkdownDocument'

interface ReadableMarkdownProps {
  text: string
}

/** A Markdown file, read-only, prepared for reading (its math as KaTeX reads
 * it, no page scripts): course files and past exams alike. Loaded lazily
 * with the viewer and KaTeX. */
export function ReadableMarkdown({ text }: ReadableMarkdownProps) {
  const value = useMemo(() => readableMarkdown(text), [text])
  return <MarkdownDocument value={value} />
}
