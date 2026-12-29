import { useMutation, useQuery } from '@tanstack/react-query'
import { Button, Group, Text } from '@mantine/core'
import { chooseStorage, storageInfo } from '@app/api/course-storage'
import { deviceClient } from '@app/api/device-client'
import { t } from '@app/i18n'
import { errorText } from '@app/lib/error-text'
import { Row } from './parts'

const STORAGE = ['courseStorage']

export function CourseStorage() {
  const { data: info, error: readError } = useQuery(
    { queryKey: STORAGE, queryFn: storageInfo, staleTime: 0 },
    deviceClient
  )
  const {
    mutate: choose,
    isPending: busy,
    error: chooseError,
  } = useMutation(
    {
      mutationFn: (reset: boolean) => chooseStorage(reset),
      onSuccess: (next) => {
        deviceClient.setQueryData(STORAGE, next)
        dispatchEvent(new Event('course-storage-changed'))
      },
    },
    deviceClient
  )
  const error = chooseError ?? readError

  return (
    <Row
      id="folder"
      group
      title="settings.courseStorage.courseFolder"
      hint={
        <>
          {info?.root && (
            <Text inherit c="ink">
              {info.root}
            </Text>
          )}
          {t('settings.courseStorage.changingItOnlyAffectsNew')}
          {error && (
            <Text inherit c="danger" role="alert">
              {errorText(error)}
            </Text>
          )}
        </>
      }
    >
      <Group gap="space4" justify="flex-end">
        {info?.canChoose && (
          <Button variant="light" disabled={busy} onClick={() => choose(false)}>
            {t('settings.courseStorage.chooseFolder')}
          </Button>
        )}
        {info?.custom && (
          <Button variant="subtle" disabled={busy} onClick={() => choose(true)}>
            {t('settings.courseStorage.useDocuments')}
          </Button>
        )}
      </Group>
    </Row>
  )
}
