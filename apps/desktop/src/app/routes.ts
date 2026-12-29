import { createElement, Fragment, type ComponentType } from 'react'
import { matchRoutes, replace, type RouteObject } from 'react-router'
import type { Course } from '@app/lib/model'
import type { Page } from '@app/lib/route-contract'
import { paths, routePatterns } from '@app/lib/paths'
import {
  isSection,
  settingsSection,
  type SectionContext,
} from '@app/pages/settings/registry'

type RouteId = keyof typeof routePatterns

const definitions = Object.entries(routePatterns).map(([id, path]) => ({
  id,
  path,
}))
const pageOf: Record<RouteId, Page> = {
  home: 'home',
  timetable: 'timetable',
  lectures: 'lectures',
  course: 'lectures',
  assignment: 'lectures',
  web: 'web',
  tools: 'tools',
  pastExams: 'pastExams',
  exam: 'pastExams',
  pastExamCourse: 'pastExams',
  settings: 'settings',
  section: 'settings',
  about: 'about',
}

export const parseRoute = (location: string) => {
  const [pathname] = location.replace(/^#/, '').split('?')
  const match = matchRoutes(definitions, pathname)?.at(-1)
  return {
    page: match ? pageOf[match.route.id as RouteId] : 'home',
    matched: Boolean(match),
    section: match?.params.section,
    courseId: match?.params.courseId,
    examCourseId: match?.params.examCourseId,
    assignmentId: match?.params.aid,
    examKey: match?.params.examKey,
    examTerm: match?.params.examTerm,
  }
}

interface RedirectOptions {
  context?: SectionContext
  courses?: Pick<Course, 'id'>[]
}

const redirectTarget = (
  route: ReturnType<typeof parseRoute>,
  { context, courses }: RedirectOptions
) => {
  if (!route.matched) return paths.home()
  if (route.page === 'settings') {
    const shown =
      isSection(route.section) &&
      (!context || settingsSection(route.section, context) === route.section)
    return shown ? undefined : paths.settings('general')
  }
  const courseId = route.courseId ?? route.examCourseId
  if (!courseId || !courses || courses.some((course) => course.id === courseId))
    return undefined
  return route.examCourseId ? paths.pastExams() : paths.lectures()
}

/** Runtime validation waits for courses/capabilities; redirects always replace history. */
export const routeRedirect = (location: string, options: RedirectOptions = {}) => {
  const target = redirectTarget(parseRoute(location), options)
  if (!target) return undefined
  const query = location.split('?')[1]
  return query === undefined ? target : `${target}?${query}`
}

/** Shared data route table. The layout owns Activities instead of rendering an Outlet. */
export const workspaceRoutes = (Layout: ComponentType): RouteObject[] => {
  const toHome: RouteObject['loader'] = ({ request }) =>
    replace(paths.home() + new URL(request.url).search)
  return [
    {
      path: '/',
      Component: Layout,
      children: [
        { index: true, loader: toHome },
        ...definitions.map(({ id, path }) => ({
          id,
          path,
          element: createElement(Fragment),
          ...(id === 'settings'
            ? {
                loader: ({ request }: { request: Request }) =>
                  replace(paths.settings('general') + new URL(request.url).search),
              }
            : {}),
        })),
        { path: '*', loader: toHome },
      ],
    },
  ]
}
