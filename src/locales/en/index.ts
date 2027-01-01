import common from './common.json'
import onboarding from './onboarding.json'
import settings from './settings.json'
import network from './network.json'
import credentials from './credentials.json'
import courses from './courses.json'
import learn from './learn.json'
import skills from './skills.json'
import opinions from './opinions.json'
import governance from './governance.json'
import tutoring from './tutoring.json'
import classrooms from './classrooms.json'
import instructor from './instructor.json'
import guardian from './guardian.json'
import plugins from './plugins.json'
import profile from './profile.json'
import organisations from './organisations.json'
import goals from './goals.json'
import sentinel from './sentinel.json'
import nav from './nav.json'
import dashboard from './dashboard.json'
import omni from './omni.json'
import update from './update.json'
import interviews from './interviews.json'
import interviewBooking from './interviewBooking.json'
import opportunities from './opportunities.json'
import notifications from './notifications.json'
import chat from './chat.json'
import speech from './speech.json'
import applications from './applications.json'
import hiring from './hiring.json'
import workspaces from './workspaces.json'

const messages = { common, onboarding, settings, network, credentials, courses, learn, skills, opinions, governance, tutoring, classrooms, instructor, guardian, plugins, profile, organisations, goals, sentinel, nav, dashboard, omni, update, interviews, interviewBooking, opportunities, chat, notifications, speech, applications, hiring, workspaces }

// The English catalog is the canonical shape all other locales conform to.
export type LocaleMessages = typeof messages

export default messages
