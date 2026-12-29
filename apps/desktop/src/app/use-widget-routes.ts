import { useEffect } from 'react'
import { onWidgetRoute } from '@app/platform/widget-links'
import { useOpenPage, type usePageNavigate } from '@app/features/navigation'
import { paths } from '@app/lib/paths'

/** Opens what a desktop widget was clicked on. */
export function useWidgetRoutes(
  storeReady: boolean,
  navigate: ReturnType<typeof usePageNavigate>
) {
  const { openAssignments } = useOpenPage()
  useEffect(() => {
    if (!storeReady) return
    return onWidgetRoute((route) => {
      switch (route.kind) {
        case 'course':
          return void navigate(paths.lectures(route.courseId))
        case 'exam':
          return void navigate(paths.exam(route.key, route.term))
        case 'assignment':
          return route.courseId
            ? void navigate(paths.lectures(route.courseId, route.id))
            : openAssignments()
        case 'assignments':
        case 'unavailableAssignment':
          return openAssignments()
        case 'sync':
          return void navigate(paths.settings('accounts'))
        case 'unavailableCourse':
        case 'timetable':
          return void navigate(paths.timetable())
      }
    })
  }, [storeReady, navigate, openAssignments])
}
