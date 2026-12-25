/* Places the finished recovery core, its parameters, the word that the check of
   the clock compares with, and the names of the features between the start-up code
   and the rest of the firmware. */
__clock_ticks = 0x02000310;
__build_features = 0x02000320;
SECTIONS {
  .recovery_parameters __recovery_parameters : {
    KEEP(*(.recovery_parameters))
  } > flash
  .clock_ticks __clock_ticks : {
    KEEP(*(.clock_ticks))
  } > flash
  .build_features __build_features : {
    KEEP(*(.build_features))
  } > flash
  .recovery_core __recovery_core : {
    KEEP(*(.recovery_core))
    __recovery_core_size = . - __recovery_core;
    . = __recovery_core_end;
  } > flash
} INSERT AFTER .entry;
ASSERT(SIZEOF(.recovery_parameters) == 12, "the parameters of the recovery core are three words")
ASSERT(__recovery_core_size > 0, "the image holds no recovery core")
ASSERT(SIZEOF(.clock_ticks) == 4, "the expected ticks are one word")
ASSERT(__recovery_parameters + SIZEOF(.recovery_parameters) <= __clock_ticks, "the parameters overlap the expected ticks")
ASSERT(SIZEOF(.build_features) == 96, "the names of the features take 96 bytes")
ASSERT(__clock_ticks + SIZEOF(.clock_ticks) <= __build_features, "the expected ticks overlap the features")
ASSERT(__build_features + SIZEOF(.build_features) <= __recovery_core, "the features overlap the recovery core")
