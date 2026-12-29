import {
  toggleStrongCommand,
  toggleEmphasisCommand,
  toggleInlineCodeCommand,
  wrapInBulletListCommand,
} from '@milkdown/kit/preset/commonmark'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import {
  LanguageDescription,
  LanguageSupport,
  StreamLanguage,
} from '@codemirror/language'
import { CrepeBuilder } from '@milkdown/crepe/builder'
import { blockEdit } from '@milkdown/crepe/feature/block-edit'
import { codeMirror } from '@milkdown/crepe/feature/code-mirror'
import { latex } from '@milkdown/crepe/feature/latex'
import { listItem } from '@milkdown/crepe/feature/list-item'
import { linkTooltip } from '@milkdown/crepe/feature/link-tooltip'
import { table } from '@milkdown/crepe/feature/table'
import { toolbar } from '@milkdown/crepe/feature/toolbar'
import { editorViewCtx, editorViewOptionsCtx, serializerCtx } from '@milkdown/kit/core'
import { Plugin } from '@milkdown/kit/prose/state'
import { $prose, replaceAll, callCommand } from '@milkdown/kit/utils'
import '@milkdown/crepe/theme/common/style.css'
import '@milkdown/crepe/theme/frame.css'
import 'katex/dist/katex.min.css'
import { Group, Text } from '@mantine/core'
import { Bold, Code, Italic, List } from 'lucide-react'
import { errorText } from '@app/lib/error-text'
import { t, type MessageKey } from '@app/i18n'
import { IconButton } from '@app/components/ui'
import { ReaderTools } from './ReaderPane'
import styles from './reader.module.scss'

const LANGUAGES = [
  LanguageDescription.of({
    name: 'C / C++',
    alias: ['c', 'cpp', 'c++'],
    extensions: ['c', 'cpp', 'h', 'hpp'],
    load: () => import('@codemirror/lang-cpp').then((m) => m.cpp()),
  }),
  LanguageDescription.of({
    name: 'Java',
    alias: ['java'],
    extensions: ['java'],
    load: () => import('@codemirror/lang-java').then((m) => m.java()),
  }),
  LanguageDescription.of({
    name: 'Python',
    alias: ['py', 'python'],
    extensions: ['py'],
    load: () => import('@codemirror/lang-python').then((m) => m.python()),
  }),
  LanguageDescription.of({
    name: 'R',
    alias: ['r'],
    extensions: ['r', 'R'],
    load: () =>
      import('@codemirror/legacy-modes/mode/r').then(
        (m) => new LanguageSupport(StreamLanguage.define(m.r))
      ),
  }),
]

const TOOLS = [
  { label: 'lms.bold', Icon: Bold, command: toggleStrongCommand },
  { label: 'lms.italic', Icon: Italic, command: toggleEmphasisCommand },
  { label: 'lms.inlineCode', Icon: Code, command: toggleInlineCodeCommand },
  { label: 'lms.bulletList', Icon: List, command: wrapInBulletListCommand },
] satisfies ({ label: MessageKey } & Record<string, unknown>)[]

interface Instance {
  editor: CrepeBuilder
  /** The text as last given or reported. */
  value: string
  /** The change under way is ours, not the person's. */
  replacing: boolean
}

const replaceText = (instance: Instance, value: string) => {
  if (value === instance.value) return
  instance.replacing = true
  instance.value = value
  try {
    instance.editor.editor.action(replaceAll(value))
  } finally {
    instance.replacing = false
  }
}

const createEditor = (root: HTMLElement, value: string, editable: boolean) => {
  const editor = new CrepeBuilder({ root, defaultValue: value })
  editor.addFeature(codeMirror, {
    languages: LANGUAGES,
    previewOnlyByDefault: true,
  })
  editor.addFeature(latex, {
    katexOptions: { trust: false, strict: 'warn' },
  })
  editor.addFeature(listItem).addFeature(table)
  if (editable) editor.addFeature(blockEdit).addFeature(toolbar).addFeature(linkTooltip)
  editor.setReadonly(!editable)
  editor.editor.config((ctx) => {
    ctx.update(editorViewOptionsCtx, (options) => ({
      ...options,
      attributes: {
        ...options.attributes,
        role: 'textbox',
        'aria-label': t('lms.noteDocument'),
        'aria-multiline': 'true',
      },
    }))
  })
  return editor
}

interface MarkdownDocumentProps {
  value: string
  onChange?: (value: string) => void
}

export function MarkdownDocument({ value, onChange }: MarkdownDocumentProps) {
  const root = useRef<HTMLDivElement>(null)
  const state = useRef({ value, onChange })
  state.current = { value, onChange }
  const current = useRef<Instance>(null)
  const [toolsReady, setToolsReady] = useState(false)
  const [error, setError] = useState<string>()
  const editable = Boolean(onChange)
  const scroll = useRef(0)
  // In a layout effect: by the time an ordinary effect is cleaned up, a page
  // being hidden has lost its layout, and the scroll position with it.
  useLayoutEffect(() => {
    const host = root.current
    return () => {
      if (host) scroll.current = host.scrollTop
    }
  }, [editable])
  useEffect(() => {
    // A separate mount prevents a late async destroy from touching a replacement editor.
    const mount = document.createElement('div')
    root.current!.append(mount)
    const editor = createEditor(mount, state.current.value, editable)
    const instance: Instance = { editor, value: state.current.value, replacing: false }
    let disposed = false
    setError(undefined)
    setToolsReady(false)
    // Captured at once: closing a tab must not lose the last keystroke.
    const capture = $prose(
      (ctx) =>
        new Plugin({
          view: () => ({
            update: ({ state: { doc } }, previous) => {
              if (disposed || instance.replacing || previous.doc.eq(doc)) return
              const markdown = ctx.get(serializerCtx)(doc)
              if (markdown === instance.value) return
              instance.value = markdown
              state.current.onChange?.(markdown)
            },
          }),
        })
    )
    if (editable) editor.editor.use(capture)
    const ready = editor
      .create()
      .then(() => {
        if (disposed) return
        current.current = instance
        setToolsReady(true)
        if (root.current) root.current.scrollTop = scroll.current
        replaceText(instance, state.current.value)
      })
      .catch((reason) => {
        if (!disposed) setError(errorText(reason))
      })
    return () => {
      disposed = true
      if (current.current === instance) current.current = null
      mount.remove()
      void ready.then(() => editor.destroy()).catch(console.error)
    }
  }, [editable])
  useEffect(() => {
    const instance = current.current
    if (instance) replaceText(instance, value)
  }, [value])
  const applyTool = ({ command }: (typeof TOOLS)[number]) => {
    const editor = current.current?.editor.editor
    editor?.action(callCommand(command.key))
    editor?.action((ctx) => ctx.get(editorViewCtx).focus())
  }
  return (
    <>
      {editable && (
        <ReaderTools>
          <Group variant="tools" role="toolbar" aria-label={t('lms.markdownTools')}>
            {TOOLS.map((tool) => (
              <IconButton
                key={tool.label}
                variant="tool"
                label={t(tool.label)}
                disabled={!toolsReady}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => applyTool(tool)}
              >
                <tool.Icon aria-hidden />
              </IconButton>
            ))}
          </Group>
        </ReaderTools>
      )}
      <div className={styles.lmsMarkdownDocument} data-markdown data-fill ref={root}>
        {error && (
          <Text size="sm" c="danger" p="space9" role="alert">
            {error}
          </Text>
        )}
      </div>
    </>
  )
}
