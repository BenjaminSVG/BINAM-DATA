load_inputs <- function(scope) {
    signature <- "Binam-script-1"
    fields <- function(line) strsplit(line, "\t", fixed = TRUE)[[1L]][-1L]
    decode_text <- function(field) {
        hex <- substring(field, 2L)
        if (!nzchar(hex)) return("")
        starts <- seq.int(1L, nchar(hex), by = 2L)
        text <- rawToChar(as.raw(strtoi(substring(hex, starts, starts + 1L), 16L)))
        Encoding(text) <- "UTF-8"
        text
    }
    decode_column <- function(records) {
        tags <- substr(records, 1L, 1L)
        kinds <- unique(tags[tags != "z"])
        values <- substring(records, 2L)
        if (identical(kinds, "n")) return(as.numeric(replace(values, tags == "z", NA_character_)))
        if (identical(kinds, "b")) return(replace(values == "1", tags == "z", NA))
        vapply(records, function(field) {
            if (field == "z") return(NA_character_)
            if (startsWith(field, "s")) return(decode_text(field))
            substring(field, 2L)
        }, character(1))
    }
    input <- file("input.tsv", open = "rt")
    on.exit(close(input), add = TRUE)
    if (!identical(readLines(input, n = 1L), signature)) stop("Invalid Binam Data input")
    repeat {
        line <- readLines(input, n = 1L)
        if (!length(line)) break
        header <- fields(line)
        count <- as.integer(header[2L])
        cols <- vapply(fields(readLines(input, n = 1L)), decode_text, character(1))
        records <- if (count > 0L) lapply(readLines(input, n = count), fields) else list()
        columns <- lapply(seq_along(cols), function(i) {
            decode_column(vapply(records, function(row) row[i], character(1)))
        })
        names(columns) <- cols
        frame <- structure(columns, class = "data.frame", row.names = seq_len(count))
        assign(decode_text(header[1L]), frame, envir = scope)
    }
}

