import { ScrollArea, Stack, type ScrollAreaProps, type StackProps } from '@mantine/core'
import type { ReactNode } from 'react'

interface ScrollColumnProps extends StackProps {
  component?: 'div' | 'nav' | 'aside' | 'section'
  head?: ReactNode
  foot?: ReactNode
  /** For the scrolling part: `viewportRef` is the element that scrolls. */
  scroll?: ScrollAreaProps
}

/** A column of which only the middle scrolls: `head` (its title row, a search)
 * and `foot` stay. The scrollbar lies over the content, so padding goes on
 * what is inside. What must fill the height left (an empty page's message)
 * stands in a plain `<Stack variant="column">`: here it is as tall as its
 * content. */
export function ScrollColumn({
  component = 'div',
  head,
  foot,
  scroll,
  children,
  ...column
}: ScrollColumnProps) {
  return (
    <Stack component={component as 'div'} variant="column" gap={0} {...column}>
      {head}
      <ScrollArea flex={1} mih={0} scrollbars="y" {...scroll}>
        {children}
      </ScrollArea>
      {foot}
    </Stack>
  )
}
