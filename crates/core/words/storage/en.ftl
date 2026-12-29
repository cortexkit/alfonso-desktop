# Backup & Restore, below the storage bar. The estimate uses the last week of backups.
too-early = Too early to say when it fills.
steady = At the last week’s pace, it isn’t filling up.
full = The storage is full.
days = { $count ->
    [one] At the last week’s pace, full in about { $count } day.
   *[other] At the last week’s pace, full in about { $count } days.
    }
weeks = { $count ->
    [one] At the last week’s pace, full in about { $count } week.
   *[other] At the last week’s pace, full in about { $count } weeks.
    }
months = { $count ->
    [one] At the last week’s pace, full in about { $count } month.
   *[other] At the last week’s pace, full in about { $count } months.
    }
years = { $count ->
    [one] At the last week’s pace, full in about { $count } year.
   *[other] At the last week’s pace, full in about { $count } years.
    }
