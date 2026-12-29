import { afterEach, beforeEach } from 'vitest'
import { installDomGlobals, installWindowGlobals, resetDocument } from './dom'
import { resetQueries } from '@app/api/query-client'
import { assignmentsRequest } from '@app/stores/assignments-request'
import { webRequest } from '@app/stores/web-request'

const scope = globalThis as unknown as Record<string, unknown>

// jsdom workers only; node suites (parsers, tooling) skip every branch below.
if (typeof globalThis.window !== 'undefined') {
  installDomGlobals(globalThis)
  installWindowGlobals(window as unknown as Window & typeof globalThis)
  beforeEach(resetDocument)
  afterEach(resetDocument)
  // Each test starts with no cached Core answers.
  beforeEach(resetQueries)
  beforeEach(webRequest.clear)
  beforeEach(assignmentsRequest.clear)
} else {
  scope.IS_REACT_ACT_ENVIRONMENT = true
}
