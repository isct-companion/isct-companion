import { createContext, memo, use, useMemo, useState, type ReactNode } from 'react'
import parse, {
  attributesToProps,
  domToReact,
  Element,
  Text,
  type DOMNode,
} from 'html-react-parser'
import { t } from '@app/i18n'
import { extension, fileFamily } from '@app/lib/file-types'
import { safeUrl } from './content'
import { CoursePicture, PictureTile, useLostPicture } from './CoursePicture'
import { FileTile } from './LmsIcon'
import styles from './lms.module.scss'

/**
 * Links that are folders in the outline (a ZIP): `of` names the folder a
 * link's address is (`lmsFile`: Core marked it as an LMS file), `render`
 * draws it. Such a link's card is replaced in place by that folder.
 */
export type LinkedFolders = {
  of: (url: string, lmsFile: boolean) => string | undefined
  render: (url: string, title: string) => ReactNode
}

interface ReadingContext {
  /** The course whose folder keeps the text's pictures. */
  courseId: string
  openLink: (url: string, title: string, anchor?: globalThis.Element) => void
  folders?: LinkedFolders
}

const Reading = createContext<ReadingContext | null>(null)

function useReading(): ReadingContext {
  const reading = use(Reading)
  if (!reading) throw new Error('useReading outside RichContent')
  return reading
}

const children = (node: Element) => node.children as DOMNode[]
const textOf = (node: DOMNode): string => {
  if (node instanceof Text) return node.data
  return node instanceof Element ? children(node).map(textOf).join('') : ''
}
const within = (node: DOMNode, name: string): Element[] => {
  if (!(node instanceof Element)) return []
  if (node.name === name) return [node]
  return children(node).flatMap((child) => within(child, name))
}

/** The address of a link Core marked as an LMS file (`lms_html`). */
const fileOf = (link: Element) =>
  link.attribs.class === 'lmsFile' ? safeUrl(link.attribs.href) : undefined

interface PictureProps {
  node: Element
  onLost: () => void
}

/** A picture in the text: as wide as the text has room for, never enlarged. */
function Picture({ node, onLost }: PictureProps) {
  const { courseId } = useReading()
  const [natural, setNatural] = useState<number>()
  const { src, ...shown } = node.attribs
  return (
    <CoursePicture
      {...attributesToProps(shown)}
      className={styles.lmsPicture}
      style={natural ? { maxWidth: `min(100%, ${natural}px)` } : undefined}
      source={src}
      courseId={courseId}
      onLoad={(event) => setNatural(event.currentTarget.naturalWidth)}
      onLost={onLost}
    />
  )
}

interface ContentLinkProps {
  node: Element
}

/** A link in teacher HTML: the pictures in it, an LMS file as a card or a
 * ZIP's folder row, or the link as written. A picture that cannot be loaded
 * leaves the file's card, until the LMS account signs in again. */
function ContentLink({ node }: ContentLinkProps) {
  const { courseId, openLink, folders } = useReading()
  const [lost, onLost] = useLostPicture()
  const url = safeUrl(node.attribs.href)
  const pictures = within(node, 'img')
  const text =
    textOf(node).trim() || pictures.map((picture) => picture.attribs.alt).join(' ')
  const file = fileOf(node)
  const title = file ? text || file.split('/').pop() || t('lms.file') : text
  const folder = url && folders?.of(url, !!file)
  if (folders && folder)
    return (
      // Keyed so another ZIP in the same place starts closed, not downloading.
      <div key={folder} className={styles.lmsLinkedFolder}>
        {folders.render(folder, title || folder)}
      </div>
    )
  const card = file && (lost || !pictures.length)
  const asWritten = () =>
    lost
      ? text
      : domToReact(children(node), {
          replace: (inner) =>
            inner instanceof Element && inner.name === 'img' ? (
              <Picture node={inner} onLost={onLost} />
            ) : (
              replace(inner)
            ),
        })
  return (
    <a
      {...attributesToProps(node.attribs)}
      {...(file && { className: card ? styles.lmsAttachmentCard : undefined })}
      onClick={(event) => {
        event.preventDefault()
        if (url) openLink(url, title || t('lms.link'), event.currentTarget)
      }}
    >
      {card ? (
        <>
          {!lost && fileFamily(file) === 'image' ? (
            <PictureTile source={file} courseId={courseId} />
          ) : (
            <FileTile family={fileFamily(file)} />
          )}
          <span className={styles.lmsAttachmentName}>{title}</span>
          <small>{extension(file).toUpperCase() || 'FILE'}</small>
        </>
      ) : (
        asWritten()
      )}
    </a>
  )
}

/**
 * The links of a list of nothing but files, which becomes a card grid. Any
 * other word in it is the teacher's, so that list stays as written with its
 * links as cards.
 */
const fileLinks = (list: Element) => {
  const links = []
  for (const item of children(list)) {
    if (!(item instanceof Element)) continue
    const [link, ...others] = within(item, 'a')
    if (item.name !== 'li' || !link || others.length) return
    if (!fileOf(link) || within(link, 'img').length) return
    if (textOf(item).trim() !== textOf(link).trim()) return
    links.push(link)
  }
  return links.length ? links : undefined
}

/** Teacher HTML as the desktop lays it out. Core has already made it safe
 * (`schedule::lms_html`); links are checked again when one is opened. */
function replace(node: DOMNode) {
  if (!(node instanceof Element)) return
  if (node.name === 'a') return <ContentLink node={node} />
  const links = /^[uo]l$/.test(node.name) && fileLinks(node)
  if (links)
    return (
      <div className={styles.lmsFileList}>
        {links.map((link, index) => (
          <ContentLink key={index} node={link} />
        ))}
      </div>
    )
}

interface RichContentProps extends ReadingContext {
  html: string
}

export const RichContent = memo(function RichContent({
  html,
  ...reading
}: RichContentProps) {
  const content = useMemo(() => parse(html, { replace }), [html])
  return (
    <Reading value={reading}>
      <div className={styles.lmsRichContent} data-rich-content>
        {content}
      </div>
    </Reading>
  )
})
