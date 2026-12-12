import { mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import { createI18n } from 'vue-i18n'
import interviews from '@/locales/en/interviews.json'
import organisations from '@/locales/en/organisations.json'
import InvitationCard from './InvitationCard.vue'
import type { HiringRecord, OrgCheck, OrgInterview } from '@/types'

const verified: OrgCheck = { domain: 'acme.example', name: 'Acme Hiring', verified: true, problem: null }
const unverified: OrgCheck = { domain: 'acme.example', name: null, verified: false, problem: 'no organisation file' }
const SLOTS = [1_900_000_000, 1_900_100_000]

function invitation(org: OrgCheck = verified): OrgInterview {
  return {
    directory_url: 'https://cloud.example',
    invite: {
      id: 'int-1', audience: 'a', nonce: 'n', organization: 'Acme', subject_did: 'did:peer:4zQmMe', role_label: 'Junior engineer',
      message: 'Let us talk.', mode: 'alexandria', proposed_slots: SLOTS, meeting_url: null, run_id: null,
      created_at: 100, expires_at: 1_950_000_000,
    },
    orgProof: null,
    org,
  }
}

function answer(decision: 'accept' | 'decline', extra: Partial<HiringRecord> = {}, response: Record<string, unknown> = {}): HiringRecord {
  return {
    id: 'int-1', kind: 'interview', directory_url: 'https://cloud.example', organization: 'Acme Hiring', role_label: 'Junior engineer',
    decision, chosen_slot: decision === 'accept' ? SLOTS[1]! : null, meeting_url: null, responded_at: '2026-12-05T10:00:00Z',
    payload_json: JSON.stringify({ response: { decision, ...response } }), ...extra,
  }
}

function mountCard(props: Record<string, unknown> = {}) {
  const i18n = createI18n({ legacy: false, locale: 'en', messages: { en: { interviews, organisations } } })
  return mount(InvitationCard, { props: { invitation: invitation(), ...props }, global: { plugins: [i18n] } })
}

const button = (wrapper: ReturnType<typeof mountCard>, name: string) => {
  const found = wrapper.findAll('button').find((b) => b.text() === name)
  if (!found) throw new Error(`no button ${name}`)
  return found
}

describe('InvitationCard', () => {
  it('shows the proposed times as a radio list and accepts the chosen one', async () => {
    const wrapper = mountCard()
    const group = wrapper.get('[role=radiogroup]')
    const radios = group.findAll('input[type=radio]')
    expect(radios).toHaveLength(2)
    expect(wrapper.find('select').exists()).toBe(false)

    expect(button(wrapper, 'Accept').attributes('disabled')).toBeDefined()
    await radios[1]!.setValue()
    await wrapper.get('textarea').setValue('See you then')
    await button(wrapper, 'Accept').trigger('click')
    expect(wrapper.emitted('respond')).toEqual([[
      { decision: 'accept', chosenSlot: SLOTS[1], note: 'See you then', declineReason: null },
    ]])
  })

  it('cannot ask for other times without a note, then sends the decline with the reason and the note', async () => {
    const wrapper = mountCard()
    await button(wrapper, 'None of these work').trigger('click')
    const send = button(wrapper, 'Ask for other times')
    expect(send.attributes('disabled')).toBeDefined()
    await send.trigger('click')
    expect(wrapper.emitted('respond')).toBeUndefined()

    const note = wrapper.get('textarea[required]')
    await note.setValue('   ')
    expect(button(wrapper, 'Ask for other times').attributes('disabled')).toBeDefined()
    await note.setValue('Any weekday after 16:00')
    await button(wrapper, 'Ask for other times').trigger('click')
    expect(wrapper.emitted('respond')).toEqual([[
      { decision: 'decline', chosenSlot: null, note: 'Any weekday after 16:00', declineReason: 'no_time_works' },
    ]])
  })

  it('declines without a reason', async () => {
    const wrapper = mountCard()
    await button(wrapper, 'Decline').trigger('click')
    expect(wrapper.emitted('respond')).toEqual([[
      { decision: 'decline', chosenSlot: null, note: null, declineReason: null },
    ]])
  })

  it('reads an answered invitation in words, never a raw status', () => {
    const accepted = mountCard({ answer: answer('accept') })
    expect(accepted.text()).toContain('You accepted')
    expect(accepted.find('[role=radiogroup]').exists()).toBe(false)

    const otherTimes = mountCard({ answer: answer('decline', {}, { decline_reason: 'no_time_works', note: 'Mornings' }) })
    expect(otherTimes.text()).toContain('You asked for other times')

    const declined = mountCard({ answer: answer('decline') })
    expect(declined.text()).toContain('You declined')
    expect(declined.text()).not.toContain('Answer sent')
  })

  it('offers no answer to an organisation that does not verify', () => {
    const wrapper = mountCard({ invitation: invitation(unverified) })
    for (const name of ['Accept', 'None of these work', 'Decline']) {
      expect(button(wrapper, name).attributes('disabled')).toBeDefined()
    }
  })
})
