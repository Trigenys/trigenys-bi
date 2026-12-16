# Exact SQL Server TIME snapshot transport

Refs #42 #77 #80. Pinned DuckDB source src/common/arrow/arrow_converter.cpp and src/function/table/arrow_conversion.cpp supports TIME_NS/Arrow ttn. Reuse TDS 100 ns ticks, Arrow Time64(Nanosecond) and native appender. Offline integration fixture exercises raw TDS money/time/datetime2/smalldatetime and NULL through actual Arrow batch conversion and DuckDB typed result. No new dependency. Live TDS decoding for these new types still requires server qualification; datetime and datetimeoffset remain unsupported. CI required.
