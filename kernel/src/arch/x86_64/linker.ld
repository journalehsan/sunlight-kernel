OUTPUT_FORMAT(elf64-x86-64)
ENTRY(_start)

PHDRS
{
    text    PT_LOAD FLAGS((1 << 0) | (1 << 2)) ; /* Execute | Read */
    rodata  PT_LOAD FLAGS((1 << 2)) ;            /* Read */
    data    PT_LOAD FLAGS((1 << 1) | (1 << 2)) ; /* Write | Read */
}

SECTIONS
{
    . = 0xFFFFFFFF80000000;

    __kernel_start = .;

    .text : {
        *(.text .text.*)
    } :text

    . = ALIGN(4096);

    .note.gnu.build-id : {
        KEEP(*(.note.gnu.build-id))
    } :rodata
    __kernel_build_id = ADDR(.note.gnu.build-id) + 16;
    ASSERT(SIZEOF(.note.gnu.build-id) == 36, "expected GNU SHA1 build ID")

    .rodata : {
        *(.rodata .rodata.*)
    } :rodata

    . = ALIGN(4096);

    .data : {
        *(.data .data.*)
    } :data

    .got : {
        *(.got .got.* .igot .igot.*)
    } :data

    . = ALIGN(4096);

    .telemetry : {
        *(.telemetry .telemetry.*)
    } :data

    . = ALIGN(4096);

    .bss : {
        *(.bss .bss.*)
        *(COMMON)
    } :data

    __kernel_end = .;

    /DISCARD/ : {
        *(.comment)
        *(.note)
        *(.note.*)
    }
}
