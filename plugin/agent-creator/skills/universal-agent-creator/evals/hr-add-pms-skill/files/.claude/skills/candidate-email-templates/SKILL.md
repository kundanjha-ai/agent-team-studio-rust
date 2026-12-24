---
name: candidate-email-templates
description: Email templates and tone rules for candidate communication at the Pune auto-parts plant (application received, interview invitation, reschedule, regret, joining documents, welcome, offer cover note). Drafts only; HR always sends. Use when drafting or reviewing any email to a candidate.
---

# Candidate email templates

**Golden rule: draft only. The HR manager reviews and sends every email personally.** This is the HR manager's explicit instruction, and it is enforced by the project settings (send, reply and forward tools are denied).

## Tone
Warm, respectful, short (under about 150 words), simple English. Address the candidate as "Dear <First name>". Sign off with `{{HRName}}, HR, {{CompanyName}}` (values in `criteria\company-profile.md`). Never include scores, internal notes, other candidates, or reasons tied to personal traits. A Hindi or Marathi version is written only when HR asks, placed below the English one.

## File format: `work\email-drafts\<date>\<candidate-id>-<type>.txt`
```
TO: <email>
SUBJECT: <subject>
---
<body>
---
PLACEHOLDERS LEFT: <list or "none">
```

## Templates (fill the <...>; anything unknown becomes [HR TO FILL: ...])

**received**: Subject: Your application for <Role> at {{CompanyName}}
Thank you for applying for the <Role> position. We have received your application and are reviewing it. If your profile matches our needs, we will contact you within <[HR TO FILL: days]> working days.

**interview**: Subject: Interview invitation: <Role>, {{CompanyName}}
We are pleased to invite you for an interview for the <Role> position.
Date: <date> · Time: <time> · Venue: <{{PlantAddress}} / Teams link> · Interviewer(s): <names/roles>
Please bring: an ID proof, a copy of your resume, and original certificates <(and safety shoes for the practical test, shop-floor roles only)>. Kindly reply to confirm your attendance. If the time does not suit you, tell us and we will try to find another slot.

**reschedule**: Subject: New interview time: <Role>
Same structure as the interview template, with the new date/time and a one-line apology.

**regret**: Subject: Your application for <Role>
Thank you for your interest in {{CompanyName}} and for the time you spent <applying / meeting us>. After careful review, we have decided to move forward with other candidates whose experience more closely matches this role's current needs. We will keep your details for <[HR TO FILL: months]> months for future openings, unless you ask us not to. We wish you every success.
(Never give personal reasons. Do not send a regret until HR has decided. The AI's "Not recommended" is not a decision.)

**documents**: Subject: Documents needed before joining: <Role>
List from the onboarding checklist (ID and address proof, education certificates, bank details, photos), plus the joining date <date> and reporting time/place.

**welcome**: Subject: Welcome to {{CompanyName}}!
Joining date, time, reporting person, what to bring, what to expect on day 1 (safety induction, plant tour), and a contact number [HR TO FILL].

**offer-cover**: Subject: Offer of employment: <Role>
A short cover note only. `[HR TO FILL: offer details and attached offer letter]`. Never write salary, CTC or terms yourself.
