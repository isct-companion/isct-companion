package app.isctcompanion.features.pastexams

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import app.isctcompanion.core.ExamNewTeacher
import app.isctcompanion.core.ExamOccasion
import app.isctcompanion.core.ExamRole
import app.isctcompanion.core.ExamUploadEdit
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t

private const val NUMBERS_SHOWN = 10

/** The subjects the material covers: the course's own, and any others. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun UploadSubjects(state: ExamUploadState) {
    val limits = state.choices.limits
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        ChoiceLabel(t("examShare.upload.subjects"))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
            state.form.subjects.forEach { entry ->
                FilterChip(
                    selected = true,
                    enabled = state.canEdit && entry.removable,
                    onClick = { state.change(ExamUploadEdit.RemoveSubject(entry.subject.code)) },
                    label = { Text(entry.subject.name) },
                    trailingIcon = if (entry.removable) ({ Icon(Icons.Rounded.Close, t("common.remove"), Modifier.size(FilterChipDefaults.IconSize)) }) else null,
                )
            }
        }
        if (limits.subjects?.let { state.form.subjects.size.toUInt() < it } != false) {
            OutlinedTextField(
                state.query, { state.query = it.limit(limits.searchQuery) },
                enabled = state.canEdit,
                placeholder = { Text(t("examShare.upload.addSubject")) },
                leadingIcon = { Icon(Icons.Rounded.Search, null) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            state.hits?.let { found ->
                if (found.isEmpty()) Text(t("examShare.noItems"), color = Theme.colors.muted, style = MaterialTheme.typography.bodySmall)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
                    found.forEach { hit ->
                        FilterChip(
                            selected = false,
                            enabled = state.canEdit,
                            onClick = { state.change(ExamUploadEdit.AddSubject(hit.code)) { state.query = "" } },
                            label = { Text("${hit.name} · ${hit.code}") },
                            leadingIcon = { Icon(Icons.Rounded.Add, null, Modifier.size(FilterChipDefaults.IconSize)) },
                        )
                    }
                }
            }
        }
    }
}

/** The teachers the site lists, any it does not yet, or all of them. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun UploadTeachers(state: ExamUploadState) {
    val limits = state.choices.limits
    val draft = state.form.draft
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        ChoiceLabel(t("examShare.teacher"))
        val naming = state.canEdit && !draft.allTeachers
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
            FilterChip(
                selected = draft.allTeachers,
                enabled = state.canEdit,
                onClick = {
                    // Common to all names no one: the picks and the unfinished name go.
                    state.edit { it.copy(allTeachers = !it.allTeachers, teacherIds = emptyList(), newTeachers = emptyList()) }
                    state.newTeacher = null
                },
                label = { Text(t("examShare.allTeachers")) },
            )
            state.form.teachers.forEach { teacher ->
                val checked = teacher.id in draft.teacherIds
                FilterChip(
                    selected = checked,
                    enabled = naming && (checked || limits.teachers?.let { draft.teacherIds.size.toUInt() < it } != false),
                    onClick = { state.edit { it.copy(teacherIds = if (checked) it.teacherIds - teacher.id else it.teacherIds + teacher.id) } },
                    label = { Text(teacher.name) },
                )
            }
            draft.newTeachers.forEachIndexed { index, teacher ->
                FilterChip(
                    selected = true,
                    enabled = naming,
                    onClick = { state.edit { it.copy(newTeachers = it.newTeachers.toMutableList().apply { removeAt(index) }) } },
                    label = { Text(listOf(teacher.familyName, teacher.givenName).filter { it.isNotEmpty() }.joinToString(" ")) },
                    trailingIcon = { Icon(Icons.Rounded.Close, t("common.remove"), Modifier.size(FilterChipDefaults.IconSize)) },
                )
            }
            FilterChip(
                selected = state.newTeacher != null,
                enabled = naming && limits.newTeachers?.let { draft.newTeachers.size.toUInt() < it } != false,
                onClick = {
                    // Closing the row drops the unfinished name, which would hold the submit back unseen.
                    state.newTeacher = if (state.newTeacher == null) ExamNewTeacher("", "") else null
                },
                label = { Text(t("examShare.upload.newTeacher")) },
                leadingIcon = { Icon(Icons.Rounded.Add, null, Modifier.size(FilterChipDefaults.IconSize)) },
            )
        }
        state.newTeacher?.let { NewTeacherRow(state, it) }
    }
}

@Composable
private fun NewTeacherRow(state: ExamUploadState, teacher: ExamNewTeacher) {
    val longest = state.choices.limits.metadataText
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
        OutlinedTextField(
            teacher.familyName, { state.newTeacher = teacher.copy(familyName = it.limit(longest)) },
            enabled = state.canEdit, singleLine = true,
            label = { Text(t("examShare.upload.familyName")) }, modifier = Modifier.weight(1f),
        )
        OutlinedTextField(
            teacher.givenName, { state.newTeacher = teacher.copy(givenName = it.limit(longest)) },
            enabled = state.canEdit, singleLine = true,
            label = { Text(t("examShare.upload.givenName")) }, modifier = Modifier.weight(1f),
        )
        TextButton(enabled = state.canEdit && teacher.familyName.isNotBlank(), onClick = {
            val named = ExamNewTeacher(teacher.familyName.trim(), teacher.givenName.trim())
            state.edit { it.copy(newTeachers = it.newTeachers + named) }
            state.newTeacher = null
        }) { Text(t("common.add")) }
    }
}

/** What the material is: its kind, year, occasion, source and notes. */
@Composable
internal fun UploadDetails(state: ExamUploadState) {
    val choices = state.choices
    val limits = choices.limits
    val draft = state.form.draft
    val role = choices.roles.firstOrNull { it.role == draft.role }
    val occasions = role?.occasions.orEmpty()
    val numbered = draft.occasion?.let { it in choices.numbered } == true
    Choices(t("examShare.upload.role"), choices.roles.map { it.role to t("examShare.role.${it.role.wire}") }, draft.role, state.canEdit) {
        state.change(ExamUploadEdit.Role(it))
    }
    if (draft.role == ExamRole.OTHER) {
        OutlinedTextField(draft.roleText, { value -> state.edit { it.copy(roleText = value.limit(limits.metadataText)) } }, enabled = state.canEdit,
            label = { Text(t("examShare.upload.roleText")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
    }
    val (recent, older) = years(choices)
    Choices(
        t("examShare.year"),
        recent.map<UInt, Pair<UInt?, String>> { it to "$it" } + (null to t("examShare.upload.unknown")),
        draft.academicYear, state.canEdit,
        more = older.map { it to "$it" },
    ) { picked -> state.edit { it.copy(academicYear = picked) } }
    // A role with one occasion (notes, other) has nothing to pick: Core sets it.
    if (occasions.size > 1) {
        Choices(
            t("examShare.occasion"),
            occasions.map<ExamOccasion, Pair<ExamOccasion?, String>> { it to t("examShare.occasion.${it.wire}") },
            draft.occasion, state.canEdit,
            hint = t("examShare.upload.pickOccasion"),
        ) { picked -> state.edit { it.copy(occasion = picked) } }
    }
    if (draft.occasion == ExamOccasion.OTHER) {
        OutlinedTextField(draft.occasionText, { value -> state.edit { it.copy(occasionText = value.limit(limits.metadataText)) } }, enabled = state.canEdit,
            label = { Text(t("examShare.upload.occasionText")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
    }
    val numberMax = limits.occasionNumberMax
    if (numbered && numberMax != null) {
        // 0 is "no number"; Core clears the number of an occasion that takes none.
        val numbers = listOf(0u) + (1u..numberMax).toList()
        fun label(number: UInt) = if (number == 0u) t("examShare.upload.noNumber") else "$number"
        Choices(
            t("examShare.upload.occasionNumber"),
            numbers.take(NUMBERS_SHOWN).map { it to label(it) }, draft.occasionNumber, state.canEdit,
            more = numbers.drop(NUMBERS_SHOWN).map { it to label(it) },
        ) { picked -> state.edit { it.copy(occasionNumber = picked) } }
    }
    Choices(t("examShare.upload.provenance"), choices.provenances.map { it to t("examShare.upload.${it.wire}") }, draft.provenance, state.canEdit) { picked ->
        state.edit { it.copy(provenance = picked) }
    }
    val answerSources = role?.answerSources.orEmpty()
    if (answerSources.isNotEmpty()) {
        Choices(t("examShare.upload.answerSource"), answerSources.map { it to t("examShare.upload.${it.wire}") }, draft.answerSource, state.canEdit) { picked ->
            state.edit { it.copy(answerSource = picked) }
        }
    }
    OutlinedTextField(draft.variant, { value -> state.edit { it.copy(variant = value.limit(limits.metadataText)) } }, enabled = state.canEdit,
        label = { Text(t("examShare.upload.variant")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
    OutlinedTextField(draft.note, { value -> state.edit { it.copy(note = value.limit(limits.note)) } }, enabled = state.canEdit,
        label = { Text(t("examShare.upload.note")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
    Text(t("examShare.uploadPublic"), color = Theme.colors.muted, style = MaterialTheme.typography.bodySmall)
}
