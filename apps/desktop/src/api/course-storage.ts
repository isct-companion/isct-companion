import { convertFileSrc } from '@tauri-apps/api/core'
import { invoke } from './native-error'

export type StorageInfo = { root: string; custom: boolean; canChoose: boolean }
export const storageInfo = (): Promise<StorageInfo> => invoke('course_storage_info')
export const chooseStorage = async (reset = false): Promise<StorageInfo> =>
  invoke('choose_course_storage', { reset })

export const localFileUrl = (path: string) => convertFileSrc(path)

/** Remove workspaces unchanged for a month; returns how many. */
export const cleanWorkspaces = () => invoke<number>('clean_workspaces')
